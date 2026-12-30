// Private worker. AMP streams 16 kHz mono f32 LE over stdin, then keeps the pipe
// open until completion. A desktop session can receive another recording
// after "done". Closing stdin also releases an idle model if AMP crashes.
#include <muscriptor/transcriber.hpp>
#if defined(GGS_HAS_VULKAN)
#include <ggml-vulkan.h>
#endif
#include <algorithm>
#include <bit>
#include <charconv>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <filesystem>
#include <iostream>
#include <memory>
#include <mutex>
#include <optional>
#include <span>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>
#include <utility>
#include <vector>
#ifdef _WIN32
#define NOMINMAX
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#else
#include <poll.h>
#include <unistd.h>
#endif

namespace {
using Clock = std::chrono::steady_clock;

// Commands follow the last sample. Zero interrupts the current chunk,
// 1..100 resumes/changes duty, EOF cancels even if the parent exits.
class Control {
    std::mutex mutex;
    int duty;
    bool pause_pending;
public:
    Control() : duty(100), pause_pending(false) {}

    void reset(int initial) {
        if (initial < 0 || initial > 100) throw std::runtime_error("invalid worker duty");
        duty = initial;
        pause_pending = !initial;
    }

    int pollDuty(bool* acknowledge = nullptr) {
        std::lock_guard lock(mutex);
        while (duty >= 0) {
            unsigned char next = 0;
#ifdef _WIN32
            DWORD available = 0;
            if (!PeekNamedPipe(GetStdHandle(STD_INPUT_HANDLE), nullptr, 0, nullptr, &available, nullptr))
                return duty = -1;
            if (!available) break;
#else
            pollfd pipe{STDIN_FILENO, POLLIN, 0};
            if (poll(&pipe, 1, 0) <= 0) break;
#endif
            if (std::fread(&next, 1, 1, stdin) != 1 || next > 100)
                return duty = -1;
            duty = next;
            pause_pending = !next;
        }
        // Only the thread at a safe boundary can acknowledge the request.
        // A second pause can arrive while still pacing the same chunk.
        if (acknowledge && pause_pending) {
            *acknowledge = true;
            pause_pending = false;
        }
        return duty;
    }

    // Check why inference stopped before reading any queued Continue command.
    bool interruptedByPause() {
        std::lock_guard lock(mutex);
        return duty == 0;
    }

    bool ready(bool gpu, Clock::duration work) {
        const auto finished = Clock::now();
        for (;;) {
            bool acknowledge = false;
            const int current = pollDuty(&acknowledge);
            if (current < 0) return false;
            if (acknowledge) {
                // All notes and the matching resume point are ahead of this
                // acknowledgment in the same ordered pipe.
                std::cout << R"({"event":"paused"})" << std::endl;
            }
            if (current > 0 && (!gpu || Clock::now() - finished >= work * (100 - current) / current))
                return true;
            std::this_thread::sleep_for(std::chrono::milliseconds(10));
        }
    }
};

int number(std::string_view s, int minimum, int maximum) {
    int value = 0;
    const auto [ptr, error] = std::from_chars(s.data(), s.data() + s.size(), value);
    if (error != std::errc{} || ptr != s.data() + s.size() || value < minimum || value > maximum)
        throw std::runtime_error("invalid numeric worker argument");
    return value;
}

int fail(msl::Error error) {
    std::cerr << msl::describe(error) << '\n';
    return error == msl::Error::Cancelled ? 2 : 1;
}

long long micros(double seconds) { return std::llround(seconds * 1000000.0); }

// The engine owns the encoding. Carry arbitrary bytes safely in one JSON line.
std::string hexPoint(std::string_view bytes) {
    constexpr char hex[] = "0123456789abcdef";
    std::string result;
    result.reserve(bytes.size() * 2);
    for (unsigned char b : bytes) {
        result += hex[b >> 4];
        result += hex[b & 15];
    }
    return result;
}

void addInstrument(msl::TranscribeOptions& options, std::string_view name) {
    const auto groups = msl::allInstrumentGroups();
    auto group = std::find_if(groups.begin(), groups.end(), [&](auto g) {
        return msl::instrumentName(g) == name;
    });
    if (group == groups.end()) throw std::runtime_error("unknown instrument group");
    if (std::find(options.instruments.begin(), options.instruments.end(), *group)
        == options.instruments.end())
        options.instruments.push_back(*group);
}

template<typename T> T readValue() {
    T value{};
    if (std::fread(&value, sizeof(T), 1, stdin) != 1)
        throw std::runtime_error("incomplete job header");
    return value;
}

std::string readString(size_t size) {
    std::string bytes(size, '\0');
    if (size && std::fread(bytes.data(), 1, size, stdin) != size)
        throw std::runtime_error("incomplete job data");
    return bytes;
}

int loadModel(const std::filesystem::path& weights, const msl::LoadOptions& load,
              std::optional<msl::Transcriber>& model) {
    if (model) return 0;
    auto loaded = msl::Transcriber::load(weights, load);
    if (!loaded) return fail(loaded.error());
    model.emplace(std::move(*loaded));
    return 0;
}

void sendUpdate(const msl::TranscriptionUpdate& update) {
    // Emit only finalized notes. Instrument labels come from the engine's
    // fixed ASCII vocabulary.
    for (const auto& n : update.new_notes) {
        auto program = n.is_drum ? 128 : n.program;
        std::cout << R"({"event":"note","program":)" << program
                  << R"(,"label":")" << msl::instrumentLabel(program)
                  << R"(","pitch":)" << n.pitch << R"(,"startUs":)" << micros(n.onset)
                  << R"(,"endUs":)" << micros(n.offset) << "}\n";
    }
    std::cout << R"({"event":"progress","fraction":)" << update.progress
              << R"(,"throughUs":)" << micros(update.finalized_through)
              << R"(,"resumePoint":")" << hexPoint(update.resume_point) << "\"}" << std::endl;
}

// Only the model survives a job. Every recording gets fresh options, control
// state, input, assembler and checkpoint. The standalone CLI stays one-shot.
int transcribe(const std::filesystem::path& weights, const msl::LoadOptions& load,
               std::optional<msl::Transcriber>& model, Control& control,
               msl::TranscribeOptions& options) {
    // Count is sent before any samples. A short read must never turn into
    // zero padding or a successful partial transcription.
    std::uint64_t count = 0;
    if (std::fread(&count, sizeof(count), 1, stdin) != 1 ||
        count == 0 || count > 16000ULL * 60 * 60 * 24)
        throw std::runtime_error("invalid PCM frame count");
    // Allocate just once. Fill from the pipe in bounded reads, including
    // recordings larger than a single platform read can handle.
    auto samples = std::make_unique_for_overwrite<float[]>(count);
    std::span<float> audio(samples.get(), count);
    for (auto rest = audio; !rest.empty();) {
        const auto n = std::min<std::size_t>(rest.size(), 65536);
        if (std::fread(rest.data(), sizeof(float), n, stdin) != n)
            throw std::runtime_error("incomplete PCM input");
        rest = rest.subspan(n);
    }

    if (const int code = loadModel(weights, load, model)) return code;
    const bool gpu = model->device().backend != "CPU";
    std::cout << R"({"event":"loaded","gpu":)" << (gpu ? "true" : "false") << "}" << std::endl;
    // MuScriptor polls between decode steps and inside CPU graphs. Interrupt
    // only this call, keeping the model and audio until the host closes stdin.
    options.should_cancel = [&control] { return control.pollDuty() <= 0; };
    size_t reported = 0;
    while (control.ready(gpu, Clock::duration::zero())) {
        const auto prior = reported;
        std::string checkpoint;
        auto started = Clock::now();
        auto result = model->transcribe(audio, options, [&](const msl::TranscriptionUpdate& update) {
            sendUpdate(update);
            reported += update.new_notes.size();
            // Both 100% updates belong to the final flush. Never replay it.
            if (!std::cout || update.progress >= 1.0f)
                return bool(std::cout) && control.pollDuty() >= 0;
            checkpoint = update.resume_point;
            if (!control.ready(gpu, Clock::now() - started)) return false;
            started = Clock::now();
            return true;
        });
        if (result) {
            // A resumed call returns only the notes after its checkpoint.
            std::cout << R"({"event":"done","count":)" << prior + result->size() << "}" << std::endl;
            return 0;
        }
        if (result.error() != msl::Error::Cancelled || !control.interruptedByPause())
            return fail(result.error());
        // A second pause before the next update must preserve the same seed,
        // including one restored from disk. ready() acknowledges after unwind.
        if (!checkpoint.empty()) options.resume_from = std::move(checkpoint);
    }
    return fail(msl::Error::Cancelled);
}

bool lowGpuMemory(const msl::LoadOptions& load) {
#if defined(GGS_HAS_VULKAN)
    if (load.device && *load.device < static_cast<size_t>(ggml_backend_vk_get_device_count())) {
        size_t free = 0, total = 0;
        ggml_backend_vk_get_device_memory(static_cast<int>(*load.device), &free, &total);
        return total && free < std::max<size_t>(512ULL << 20, total / 10);
    }
#else
    (void)load;
#endif
    return false;
}

int run(const std::vector<std::filesystem::path>& args) {
    static_assert(std::endian::native == std::endian::little && sizeof(float) == 4);
    // Session features can change without invalidating saved engine checkpoints.
    if (args.size() == 2 && args[1] == "--session-features") {
        std::cout << "preload interruptible-pause\n";
        return 0;
    }
    const bool runtime = args.size() == 2 && args[1] == "--runtime";
    if (runtime || (args.size() == 2 && args[1] == "--engine-id")) {
        std::cout << "muscriptor/" AMP_ENGINE_REVISION "/amp-2\n";
        if (!runtime) return 0;
    }
    if (runtime || (args.size() == 2 && args[1] == "--instruments")) {
        for (auto group : msl::allInstrumentGroups())
            std::cout << msl::instrumentName(group) << (runtime ? ' ' : '\n');
        if (!runtime) return 0;
        std::cout << '\n';
    }
    if (runtime || (args.size() == 2 && args[1] == "--devices")) {
        int i = 0;
        for (const auto& device : ggs::availableDevices())
            std::cout << i++ << "  " << device.backend << "  " << device.name << '\n';
        return 0;
    }
    const bool session = args.size() == 4 && args[1] == "--session-v1";
    if (!session && args.size() < 5) throw std::runtime_error("use AMP to start this worker");
    std::setvbuf(stdin, nullptr, _IONBF, 0);
    Control control;
    msl::LoadOptions load;
    load.should_cancel = [&] { return control.pollDuty() < 0; };
    const auto devices = ggs::availableDevices();
    if (devices.empty()) throw std::runtime_error("no inference devices available");
    if (args[3] == "cpu") load.device = devices.size() - 1;
    else if (args[3] != "auto") load.device = number(args[3].string(), 0, int(devices.size()) - 1);
    std::optional<msl::Transcriber> model;
    do {
        msl::TranscribeOptions options;
        bool resume = false;
        if (session) {
            // Ignore late duty bytes from the completed job. The parent
            // waits for 'P' before sending an idle check (254) or job (255)
            // so the loader's cancellation check cannot consume a command.
            for (;;) {
                const int byte = std::fgetc(stdin);
                if (byte == EOF) return 0;
                if (byte == 255) break;
                if (byte == 253) {
                    if (const int code = loadModel(args[2], load, model)) return code;
                    std::cout.put('P').flush();
                    continue;
                }
                if (byte == 254 && model && model->device().backend == "Vulkan" && lowGpuMemory(load))
                    return 0;
                if (byte > 100 && byte != 254) throw std::runtime_error("invalid session command");
            }
            options.n_threads = readValue<uint16_t>();
            control.reset(readValue<uint8_t>());
            const auto n = readValue<uint8_t>();
            if (n > msl::allInstrumentGroups().size()) throw std::runtime_error("too many instruments");
            for (int i = 0; i < n; ++i)
                addInstrument(options, readString(readValue<uint8_t>()));
            resume = true;
        } else {
            options.n_threads = number(args[2].string(), 0, 65535);
            control.reset(number(args[4].string(), 0, 100));
            resume = args.size() > 5 && args[5] == "--resume";
            for (size_t i = resume ? 6 : 5; i < args.size(); ++i)
                addInstrument(options, args[i].string());
        }
        if (resume) {
            auto size = readValue<uint32_t>();
            if (size > 8 * 1024 * 1024 || (!session && !size))
                throw std::runtime_error("invalid resume point size");
            options.resume_from = readString(size);
        }
        const int code = transcribe(args[session ? 2 : 1], load, model, control, options);
        if (code) return code;
    } while (session);
    return 0;
}
} // namespace

#ifdef _WIN32
int wmain(int argc, wchar_t** argv) {
    _setmode(_fileno(stdin), _O_BINARY);
#else
int main(int argc, char** argv) {
#endif
    try {
        std::ios::sync_with_stdio(false);
        return run({argv, argv + argc});
    } catch (const std::exception& error) {
        std::cerr << error.what() << '\n';
        return 1;
    }
}
