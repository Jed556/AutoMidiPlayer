// Exercise the actual Windows upload path with a small, generated checkpoint.
#define NOMINMAX
#include <windows.h>

#include "format.hpp"
#include "gguf_file.hpp"
#include "muscriptor/error.hpp"
#include <ggml-backend.h>
#include <ggml-cpu.h>
#include <ggml.h>
#include <gguf.h>

#include <algorithm>
#include <filesystem>
#include <iostream>
#include <memory>
#include <numeric>
#include <stdexcept>
#include <vector>

namespace fs = std::filesystem;

namespace {
void check(bool ok, const char* message) {
    if (!ok) throw std::runtime_error(message);
}

struct Fixture {
    fs::path dir = L"AMP 読込 " + std::to_wstring(GetCurrentProcessId());
    fs::path path = dir / L"演奏.gguf";

    Fixture() { check(fs::create_directory(dir), "fixture directory already exists"); }
    ~Fixture() {
        std::error_code ec;
        fs::remove(path, ec);
        fs::remove(dir, ec);
    }
};

void writeModel(const fs::path& path, const std::vector<float>& data) {
    std::unique_ptr<ggml_context, decltype(&ggml_free)> ctx(
        ggml_init({8 << 20, nullptr, false}), &ggml_free);
    std::unique_ptr<gguf_context, decltype(&gguf_free)> model(gguf_init_empty(), &gguf_free);
    check(ctx && model, "cannot allocate fixture");
    // Force padding between the tensors and a partial final block.
    auto* head = ggml_new_tensor_1d(ctx.get(), GGML_TYPE_F32, 1);
    ggml_set_name(head, "head");
    *static_cast<float*>(head->data) = -17.5f;
    gguf_add_tensor(model.get(), head);
    auto* body = ggml_new_tensor_1d(ctx.get(), GGML_TYPE_F32, data.size());
    ggml_set_name(body, "body");
    std::copy(data.begin(), data.end(), static_cast<float*>(body->data));
    gguf_add_tensor(model.get(), body);
    check(gguf_write_to_file(model.get(), msl::utf8(path).c_str(), false), "cannot write GGUF");
}

auto readCount() {
    IO_COUNTERS counters{};
    check(GetProcessIoCounters(GetCurrentProcess(), &counters) != 0, "cannot read I/O counters");
    return counters.ReadOperationCount;
}

template<class F> void expectFailure(msl::Error expected, F upload) {
    try {
        upload();
    } catch (const msl::Exception& error) {
        if (error.error() == expected) return;
        throw;
    }
    throw std::runtime_error("expected upload to fail");
}
} // namespace

int main() try {
    Fixture fixture;
    std::vector<float> data((1 << 20) + 3);
    std::iota(data.begin(), data.end(), 0.0f);
    writeModel(fixture.path, data);
    std::unique_ptr<ggml_backend, decltype(&ggml_backend_free)> cpu(
        ggml_backend_cpu_init(), &ggml_backend_free);
    check(cpu != nullptr, "cannot initialize CPU backend");

    const auto total = (1 + data.size()) * sizeof(float);
    std::vector<std::size_t> progress;
    auto observe = [&](std::size_t done, std::size_t bytes) {
        check(bytes == total, "unexpected upload size");
        progress.push_back(done);
    };
    msl::GgufFile model(fixture.path);
    const auto before = readCount();
    model.upload(cpu.get(), observe);
    const auto reads = readCount() - before;
    // Leave room for runtime overhead. The old filebuf needed over 1,000 reads.
    std::cout << "4 MiB upload used " << reads << " reads\n";
    check(reads < 64, "upload fell back to small reads");
    check(progress == std::vector<std::size_t>{0, sizeof(float), total}, "incorrect progress");
    check(msl::tensorToFloat(model.get("head")) == std::vector<float>{-17.5f}, "wrong first tensor");
    check(msl::tensorToFloat(model.get("body")) == data, "wrong second tensor");

    progress.clear();
    expectFailure(msl::Error::Cancelled, [&] {
        msl::GgufFile cancelled(fixture.path, cpu.get(), [&](auto done, auto bytes) {
            observe(done, bytes);
            if (done) throw msl::Exception(msl::Error::Cancelled, "cancel after first tensor");
        });
    });
    check(progress == std::vector<std::size_t>{0, sizeof(float)}, "cancellation ignored");

    // Truncate after parsing so the failure comes from the tensor read.
    msl::GgufFile truncated(fixture.path);
    fs::resize_file(fixture.path, fs::file_size(fixture.path) - 64);
    progress.clear();
    expectFailure(msl::Error::InvalidCheckpoint, [&] { truncated.upload(cpu.get(), observe); });
    check(progress == std::vector<std::size_t>{0, sizeof(float)}, "reported a partial tensor");
    check(fs::remove(fixture.path), "checkpoint still open");
    return 0;
} catch (const std::exception& error) {
    std::cerr << error.what() << '\n';
    return 1;
}
