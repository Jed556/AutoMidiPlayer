# Transcription verification

## Native model packages

Use a temporary profile and a catalog with workers signed by a key the AMP build trusts. For local development, follow [the desktop staging guide](README.md#desktop-models). Test each worker with a recording you own or a generated test signal.

1. Open **Transcription → Models**. Verify that MuScriptor Small, MuScriptor Medium, MuScriptor Large and dettato appear in that order, with dettato selected on first open. Refresh the catalog and check that discovery alone downloads no weights or executables.
2. Install MuScriptor Small, then Medium. Inspect `Models/MuScriptor` for both weight files, a catalog and one worker shared by both sizes. Switch to dettato and confirm that its files are in `Models/dettato`. Check the corresponding attribution and license terms in **About → Licenses → AI Models**.
3. Disconnect from the network. Transcribe the same clip with each engine. Confirm MuScriptor offers progressive review and recovery, while dettato returns one complete score and supports Stop. Compare the available instrument names with each installed worker's `--instruments` output and try a subset.
4. For dettato, compare a high-rate source with a low-rate copy. Confirm the worker gets 44.1 kHz mono and the original rate. Sources below 40 kHz must skip drum detection. Check that MuScriptor still gets 16 kHz mono.
5. In a disposable copy only, verify that a damaged archive, invalid signature or changed executable fails before inference. Confirm completed results still open. Test an older `Models/Default` installation separately and verify that its MuScriptor files survive the folder move.

### Automated package checks

After staging both worker ZIPs, put the pinned [dettato GGUF](https://huggingface.co/kobimusic/dettato-gguf/resolve/44af4cb592043d2ab71fdff422df70d8750b4fd9/dettato-f16.gguf) in `target/transcription/models/`. Set `AMP_TRANSCRIBER_CATALOG` to a local manifest beside `muscriptor-medium-f16.gguf`. Run these commands from the AMP repository root.

```sh
cargo test --locked -p auto-midi-player --lib converter::addons::tests::native_ -- --ignored --test-threads=1
node scripts/test-hosted-provider.mjs --with-dettato
```

The native tests use temporary installations and a 48 kHz test signal to exercise instrument discovery and local transcription. The HTTPS fixture also checks a clean download of dettato, reuse after restart and the absence of audio uploads for the local job.

## Local conversion

Windows x64 was exercised with a Ryzen 7 5800H (16 logical CPUs), an NVIDIA RTX 3060 Laptop GPU, a 44.1 kHz stereo test signal and the verified Medium GGUF. The CPU and Vulkan kits were built from the revisions in [the build script](../../scripts/build-transcriber.mjs). The [reproduction steps](README.md) use the packaged executables, AMP's parser and its GeneralUser GS preview synthesizer. Neither the CLI nor its worker needs network access.

The original Windows tests installed the MuScriptor catalog under `Models/Default` in app data. The pinned [GGUF weights](https://huggingface.co/DamRsn/muscriptor-gguf/tree/d7045f94e8b19427f4ff9542975035e66596e51c/v1) have the following identities.

| Size | Bytes | SHA-256 |
| --- | ---: | --- |
| Small | 209,425,152 | `925f55af65a20ebc4f8b45ceaf095a12b72493d436cb112623cd0041a1af23d4` |
| Medium | 618,442,496 | `3850cc9e5b436b17a09bd25b8f2615cb3366ab96a71e7b50f73a793a917fdf03` |
| Large | 2,739,142,176 | `35a750fb1ab1e77195cdc2c0b9b4aeea2f4d59f11f729f02af9920c4854ef72e` |

The initial conversion checks used Medium. The [Windows reader checks](#windows-model-reader) also covered Small and Large. See the [license notices](../../THIRD-PARTY-LICENSES.md) for the model terms and native dependencies.

| Probe | Observed result |
| --- | --- |
| Repeated piano attacks, automatic | 15 notes. Automatic detection labeled the piano sample as acoustic guitar on this run. |
| Same WAV, explicit acoustic piano | 15 piano notes. |
| Repeated piano plus percussion, both targeted | Two named parts with 15 piano notes and 16 drum hits. Percussion used channel 10. |
| Silence | No notes, no empty file written. |
| Missing executable, invalid checksum or malformed GGUF | Conversion failed without replacing an existing MIDI. |
| Cancellation and pacing | A suspended worker exited on cancellation. A Vulkan job resumed without waiting out its full 1% duty delay after raising the target to 100%. |

The MIDI tests compare each exported part with the model output, including labels, note counts and source times within a 500 µs tick. The parser and software renderer check instruments, percussion and repeated attacks. Synthetic selections exercise 15 versus 16 simultaneous melodic programs, excluding the reserved drum channel. These tests measure preservation of the model's output. They do not establish transcription accuracy for arbitrary recordings.

## Resource observations

Keep the default at half the available CPU threads, rounded down with a minimum of one. In a consecutive pair of runs on this machine with the same seven-second probe, the eight-thread configuration completed in 5.91 seconds. The engine default completed in 12.32 seconds. Their respective 95th-percentile times from the scheduled wakeup to a rendered preview block were 5.28 ms and 29.55 ms. Both stayed inside the simulated 185.76 ms single-block buffer. Other runs varied substantially with concurrent work. Running two inference processes at once caused severe contention. AMP admits one local job at a time per process.

The Vulkan pacing experiment flushed both chunks and returned the same number of notes at 100% and 25%. The first chunk took roughly 17 seconds in the 25% run and was followed by about 51 seconds of idle time. Reducing the average work rate can still leave an expensive first chunk. The control changes the delay between chunks and leaves driver settings alone. Game frame times, physical output latency and hardware underruns still need an interactive test.

## Desktop Converter checks

On Windows, a locally installed Medium model transcribed a seven-second synthetic WebM with video listed first. CPU and automatic device selection (NVIDIA RTX 3060 Laptop GPU using Vulkan) each returned two tracks and 31 notes. Reopening the temporary draft preserved both versions. The format test compares four seeks with a sequential decode and checks the model input against the same audio clock. Compressed audio can include a final codec frame of padding.

Run these additional tests explicitly. The first needs FFmpeg with the encoders used in the test fixture. The second contacts the pinned public weight host and cancels after the first chunk. The third needs a staged worker, `AMP_TRANSCRIBER_CATALOG` pointing to the local manifest with Medium alongside it under its original filename, and `AMP_CONVERTER_PROBE` pointing to an original recording with detectable notes.

```sh
cargo test --locked -p amp-core --test transcription_audio -- --include-ignored
cargo test --locked -p auto-midi-player --lib live_model_redirect_and_cancellation -- --ignored
cargo test --locked -p auto-midi-player --lib real_desktop_conversion -- --ignored
node --test tests/converter.test.mjs tests/library.test.mjs tests/licenses.test.mjs
```

## Model catalog refresh

Use a temporary profile and inspect `Models/MuScriptor/last-check.json` after each visit to **Transcription**. A successful fetch has matching `lastAttempt` and `lastSuccess` timestamps and no error. The bundled manifest also works offline, so seeing the four models alone cannot confirm a live fetch.

On Windows, a profile without a saved interval started with **Every time Transcription opens**. Reopening Transcription two seconds after a successful check refreshed the Default catalog and both published test catalogs. Selecting **Daily** kept those timestamps on the next visit and after restarting AMP.

With **Daily** selected, AMP recovered a cached HTTP 404 on the next visit. A failed published source retried on that visit while a second source with a recent success kept its cache. With a successful check from 20 minutes earlier, **Every Hour** reused the catalog and **Every 10 Minutes** fetched it. An immediate return kept the new timestamp. **Manual only** survived a restart and kept the failed record until **Models → Refresh now** succeeded. No weight files were downloaded.

## Windows model reader

Run the following from the repository root on Windows with the default CPU build.

```sh
node scripts/build-transcriber.mjs --worker-only
ctest --test-dir target/transcription/build -R windows-gguf-reader --no-tests=error --output-on-failure
```

The test creates a two-tensor GGUF under a Unicode path. It checks every value, padding, byte progress, cancellation between tensors and a short read after the metadata has been parsed. It counts read operations during upload so a slow machine can pass without a timing threshold. The Windows x64 release build needed three reads for the 4 MiB fixture.

For a full comparison, use the same generated WAV and verified weights with the old and new workers. Compare the entire `--session-v1` response on each backend separately. On Windows x64, Small, Medium and Large produced byte-identical responses before and after the change on both CPU and Vulkan, including notes, progress and resume points. Large exercised offsets beyond 2 GiB. A second Medium job in the same process reused the model on both backends.

### Windows x64 comparison on December 29, 2026

Six pairs of release workers alternated order on the RTX 3060 Laptop GPU with Medium F16 and the same prepared 21 s recording. The median time from sending the last sample to the loaded event fell from 1.35 s to 0.87 s. Windows process I/O counters for that interval fell from 151,183 reads to 210 for the same 618,442,752 bytes. Repeats used zero model reads. A checkpoint from the old worker resumed at 9.8 s and reproduced all 46 notes. Both CLI exports were byte-identical.

The desktop comparison held the AMP executable fixed and changed only its worker. These are median seconds from Transcribe to the first captured frame with notes over six runs per condition. Cold runs started new processes with preloading off and normal Windows caches. Repeats kept the same worker. All 48 desktop results matched the reference files byte for byte.

| Recording | Previous cold | New cold | Previous repeat | New repeat |
| --- | ---: | ---: | ---: | ---: |
| 21 s WAV | 2.76 | 2.56 | 0.97 | 0.95 |
| 200.6 s FLAC | 2.95 | 2.29 | 1.03 | 0.99 |

The first-note timings exclude app launch, audio import and writing a MIDI file. Treat small differences on repeats as inconclusive. The workers already had the weights loaded.

## Local startup and model lifetime

Use a generated multi-batch recording with early notes and enough free memory to keep Medium loaded. Set `AMP_PACKAGED_CONVERTER_DIR` to the absolute directory containing the built worker, `AMP_TRANSCRIBER_CATALOG` to the installed manifest beside Medium and `AMP_CONVERTER_PROBE` to the recording. The core test uses `AMP_TRANSCRIBER_KIT` for the same worker directory and `AMP_TRANSCRIBER_PROBE` for the recording.

```sh
cargo test --locked --release -p auto-midi-player --lib real_desktop_startup -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p auto-midi-player --lib real_desktop_preload -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p auto-midi-player --lib real_desktop_recovery_through_idle_pause_park_and_restart -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p amp-core --lib preload_hands_off -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p amp-core --lib session_reuses_model_only -- --ignored --test-threads=1 --nocapture
cargo test --locked --release -p amp-core --lib pause_interrupts_decode -- --ignored --test-threads=1 --nocapture
```

The `interruptible-pause` worker feature lets an active decode return to its last completed update. The Medium test pauses before the first update, after notes have been published and again before the retry finishes. Check that the update count stays fixed at each pause and compare the entire score with an uninterrupted run in the same worker.

On Windows, an 11-second pulsed 440 Hz test signal at 16 kHz was sent through the session pipe. The first pause was requested 65 ms after the loaded event. With Large on an RTX 3060 Laptop GPU, the previous worker took 24.92 s to acknowledge that pause. The updated worker took 0.60 s. Five pauses, including two after restoring a checkpoint, took 0.57–0.66 s. All 36 notes and the checkpoint bytes matched the uninterrupted run. These times cover the worker pipe only. A GPU operation already in flight can still delay acknowledgment.

The packaged worker advertises `preload` through `--session-features`. In a session, command 253 loads only the weights. The worker writes one `P` when ready. The parent waits for this acknowledgement before an idle memory check (254) or a job header (255). The engine ID remains compatible with existing checkpoints.

For cold comparisons, turn off **Preload models when opening audio** and launch a new process. With preloading on, test the first available click separately from a click after the worker acknowledges the load. Record the time from confirming the file as well as the time from Transcribe. Confirm that there is no job before the click, only one worker handles the load and subsequent repeat, and the score matches the cold run. Use a separate idle test to confirm unused weights are released even with Transcription open.

The desktop test runs three pairs with the actual local worker, a temporary model copy and temporary drafts. Compare the median time to first finalized notes and completion for newly loaded and reused workers. Import and initial checks precede the timer. The test changes selection during each first job, reselects the original model during its grace period and compares every saved note. It exercises immediate release, custom expiry and game focus. The core test changes the instrument request, resumes a checkpoint, terminates an idle process and checks recovery without replaying prior notes.

In Settings, switch between Adaptive, Custom duration and Unload immediately. Confirm the time fields slide in and out with the chosen animation timing, stay out of keyboard navigation when hidden, and switch instantly with reduced motion or animations off. Reopen AMP and verify the custom time and playback resume delay remain independent.

With Adaptive selected, watch the local worker process after a successful transcription. Stay on Transcription for more than a minute. The same process should remain alive. Leave while listening to the MIDI and check that the minute begins when playback ends. Repeat with only the source recording playing and time the minute from leaving the page.

While a job is running, choose a different model and let the job finish. Check that the original worker stays alive for about ten seconds after the result appears, then exits. Repeat and switch back within that window. The original worker should remain available. Downloading or deleting an unrelated model should leave the deadline unchanged. Starting a new transcription on another model should bypass the wait.

### Windows x64 preloading on December 29, 2026

Eight rounds per recording compared the same release build with preloading off, with an immediate click after opening audio and with the model already ready. Every first pass used a fresh app process, Medium F16, automatic targeting and Vulkan on an RTX 3060 Laptop GPU. Windows and driver caches stayed intact.

Median seconds to the first captured notes are shown below. The Open clock begins at file confirmation. Both immediate cases used the first enabled Transcribe button. The ready case deliberately waited for an idle check after the model loaded.

| Recording | Open, off | Open, immediate | Click, off | Click, immediate | Click, ready |
| --- | ---: | ---: | ---: | ---: | ---: |
| 21 s WAV | 2.77 s | 2.51 s | 2.25 s | 1.92 s | 1.05 s |
| 200.6 s FLAC | 3.18 s | 2.64 s | 2.25 s | 1.45 s | 1.05 s |

The same worker was present before the click and delivered the first score in all 16 immediate cases. Each of the 48 AMP sessions kept its worker for a second transcription. All 96 scores matched the corresponding reference file byte for byte. In separate checks, an unused preload expired after 60.63 s on the page, leaving Transcription released an unused worker in about 0.30 s, and opening a completed version started no worker. The CPU-only and Vulkan workers both passed the handoff and device-change test.

## Launch and audio import

For a launch comparison, keep the same library, startup page and update preferences in both builds. Alternate release builds. Start each session in a fresh process with the same installed weights and no previous draft for the test file. Record the first enabled **Open Audio** control, file confirmation, the first enabled **Transcribe** control, the click, the first visible piano roll notes and the first enabled save control. Report time in the file picker separately. Run with preloading on and off. For a repeat, check whether the worker and model actually stayed loaded.

The splash still uses its original fade and crossfade. On an existing profile, settings, platform information and the data location can load concurrently. Watch the configured MIDI folder before scanning it. The interface and game settings can load during that scan. The library and queue must see the completed scan. A fresh installation still waits for setup to finish.

On a new single-file import, the preview uses the waveform that was just saved. Reopening a draft or selecting a recording from a batch checks its link. Transcribing still verifies the source. Test a moved or replaced file, a missing imported draft and an oversized recording. The temporary encoder queues at most one 128 KiB block and discards partial input above the 32 MiB preparation limit. The waveform scan continues to the end of the recording.

```sh
node --test tests/startup.test.mjs tests/settings.test.mjs tests/queue.test.mjs tests/library.test.mjs tests/converter.test.mjs
cargo test --locked --release -p amp-core --lib transcription::audio::tests
cargo test --locked --release -p amp-core --test transcription_audio
cargo test --locked --release -p auto-midi-player --lib converter::
```

The waveform test checks fractional frame boundaries and compaction against the streaming reader. With FFmpeg installed, include the ignored audio format test above to compare the prepared samples byte for byte across codecs.

### Windows release comparison, December 29, 2026

With Medium F16 on an RTX 3060 Laptop GPU using Vulkan, six rounds per recording compared the previous preloading build with the launch and import changes. Each fresh process opened on Transcription with 359 test songs, populated disk caches and an unloaded model. The test profile enabled update checks and used an unavailable local HTTP proxy. Exclude file selection time from launch totals. Count the Windows dialog handoff in import.

| Median with preloading enabled | 21 s WAV, before → after | 200.6 s FLAC, before → after |
| --- | ---: | ---: |
| Confirm file → Transcribe enabled | 0.55 → 0.47 s | 1.08 → 0.67 s |
| Launch → Transcribe enabled | 2.40 → 2.20 s | 2.98 → 2.48 s |
| Launch → first visible notes | 4.59 → 4.57 s | 4.67 → 4.58 s |
| Launch → save enabled | 5.29 → 5.23 s | 16.35 → 16.32 s |

Across the 24 matched launches per build with preloading on and off, median time to Open Audio went from 1.80 s to 1.72 s. Separate instrumented launches were nearly even. The larger gain was in import. With preloading enabled, Transcribe became available sooner in all 12 launch pairs. Clicking earlier left more of the model load after the click. Compare from file confirmation as well as from the click.

All 120 AMP results, including repeats and deliberately completed preloads, matched their reference scores byte for byte. In separate reader checks, 28 decodable recordings matched the previous waveform metadata and prepared model input where available. A video-only WebM was rejected in both builds.

## Completed-version review and saving

On Windows, the desktop worker transcribed a generated seven-second WAV and a WebM with VP9 video first and stereo Opus audio second. With the installed Medium model, CPU and automatic device selection (NVIDIA RTX 3060 Laptop GPU) each returned two tracks and 31 notes for both inputs. For each recording, the test combined a track from each run into V3, removed V1, reopened the draft with a new Converter instance, encoded V3 and parsed all 31 note attacks from the MIDI.

The native tests also cover these cases.

- The preview resamples 8 kHz and 48 kHz recordings on the same clock as the SoundFont renderer. A seek into a held note, changes to the listening mix and two parts with the same program exercise voice isolation. The waveform peaks are checked against rendered samples.
- Piano from V1 plus Bass and Drums from V2 remain intact after removing both source versions and reopening the draft. Timing, velocity, programs, labels and track choices are checked independently.
- Saving to temporary folders and a temporary library exercises the real MIDI encoder and importer. Both destinations preserve the same bytes through preview changes. The tests reopen the output files and check the 15-program boundary, percussion, channel sharing, omitted tracks, duplicate detection, unavailable folders, cancellation and name conflicts.

The browser fixture exercises the real renderer with simulated desktop commands. At 840 × 550 and 1280 × 720 it covered the split view, mixing, track selection, combination, version switching, a moved recording and both confirmation dialogs. See the Windows checks below for the native Open and Export dialogs. Physical output and game integration still need an interactive test.

## Progressive preview

On Windows, a 21-second generated stereo WAV exercised the installed Medium model on CPU and automatic device selection (NVIDIA RTX 3060 Laptop GPU, Vulkan). Both runs produced two tracks and 95 notes. The live reader observed 0, 19, 43, 65 and 95 notes at confirmed times of 0, 4.8, 9.8, 14.8 and 21 seconds. The last read covered two callbacks. Each observed track prefix matched the stored result. Reopening the combined version and parsing its MIDI yielded all 95 attacks. Poll timing can change how many callbacks arrive together.

The native tests compare a progressively extended score against a preloaded one sample by sample. Cases include a new instrument during a sustain, late notes, silence, repeated balance changes, a held note after seeking, and new instruments during a solo. Cursor tests check duplicate reads, final-only providers, cancellation, multiple 100% callbacks and draft and version isolation.

The renderer tests and the local browser fixture cover stopping at the shared boundary, resuming manually, listening ahead with Original, changing versions during conversion, and restoring the latest notes and solo settings after leaving the page. A simulated Large version exercised switching from Medium at the same time. The model runs above used Medium only. The fixture checked the disabled Save buttons at 100% before completion and the compact layout with the track sidebar open at 736 × 600.

Use the desktop test above with a multi-chunk recording and add these focused checks.

```sh
cargo test --locked -p amp-core --lib transcription::
cargo test --locked -p auto-midi-player --lib converter::jobs::tests
node --test tests/converter.test.mjs tests/studio.test.mjs tests/library.test.mjs tests/clear-data.test.mjs
```

## Draft recovery and game playback protection

On Windows x64 the desktop service used a linked, generated 21-second WAV, the local Medium installation and a temporary draft directory. It paused, released the worker, reopened the same draft in a new service and resumed with one CPU thread. The saved result had two tracks and 95 notes. A separate worker test compares all tracks and notes after restarting from intermediate and final engine checkpoints with an uninterrupted run.

With the Vulkan worker on an RTX 3060 Laptop GPU, simulated foreground and live MIDI signals exercised **Pause and unload**, throttled progress at a 25% target, a held input, a new tap during the countdown and reloading on Continue with a changed thread limit. The service confirmed Stop and persisted the stopped version. These tests do not measure game frame rate.

A forced-shutdown test terminated an isolated desktop test process after a durable checkpoint. A fresh service recovered 19 notes at 4.8 seconds. An attempt with a mismatched model digest failed without changing that preview. Continuing with Medium recovered all 95 notes exactly, including their timings, and preserved the earlier version’s Save selection.

Use a staged worker, a local `AMP_TRANSCRIBER_CATALOG` and a multi-chunk generated WAV in `AMP_CONVERTER_PROBE` for the opt-in desktop checks. The focus test requires a supported GPU.

```sh
cargo test --locked -p auto-midi-player --lib real_desktop_recovery -- --ignored --nocapture --test-threads=1
cargo test --locked -p auto-midi-player --lib real_desktop_worker_focus -- --ignored --nocapture
node --test tests/converter.test.mjs tests/conversion-protection.test.mjs tests/queue.test.mjs tests/midi-input.test.mjs tests/settings.test.mjs
```

Renderer tests use controlled game, device and IPC responses. A local browser fixture checks the two settings views, compact controls, the countdown, missing-file recovery and the decision dialog. Test the actual OS foreground handoff, tray restoration, global hotkeys, physical MIDI input and Wayland focus handling separately.

## Local model add-ons

The regular tests exercise discovery, approval, changed addresses, malformed files and provider events with temporary storage and loopback servers. The core tests parse both bundled manifests and local fixtures. The live check below reads the example provider’s own manifest. Run the template, MuScriptor and dettato repositories’ own `npm test` suites after installing their development tools with `npm ci`.

For a live check, start `npm run example` in the `amp-model-template` checkout using Node.js 22 or later. With the default port, run the following from Auto MIDI Player in a separate PowerShell window.

```powershell
$env:AMP_PROVIDER_DEMO = 'http://127.0.0.1:8765'
cargo test --locked -p auto-midi-player --lib converter::addons::tests::local_api_ -- --ignored --nocapture
```

The test uses a generated ten-second tone. It inspects live notes, pauses and continues, releases a job, reopens the draft in a fresh Converter, compares the resumed result with the final-only provider and checks that Stop was confirmed. Set `AMP_PROVIDER_LONG_PAUSE` to `yes` to hold the job for 325 seconds, longer than the example provider's idle expiry. Remove that variable for the short run.

For the offline file path, stage the transcription worker and set `AMP_TRANSCRIBER_CATALOG` to a local MuScriptor manifest with the Medium GGUF beside it. This check links the installed file, transcribes a generated tone, removes only the link, and reads the same file through its manifest.

```sh
cargo test --locked -p auto-midi-player --lib converter::addons::tests::local_medium_ -- --ignored --nocapture
```

In the desktop app, open **Converter → Models → Add Custom**. Connect to the running example service or add the examples folder and approve its endpoint. Check that both entries reach the track review, that leaving Converter keeps an active job running, and that removing the entry preserves all linked files. The renderer fixture exercises these controls with simulated native responses. The live service and linked-file checks run through the Rust desktop backend.

## Published catalogs and hosted jobs

Run these checks from the AMP repository. The Node integration script requires OpenSSL, FFmpeg with libvpx and libopus, and a working Rust desktop test build. It generates a five-second WebM with video and two separate test tones, creates a temporary TLS certificate and starts a server bound to loopback. The Rust test build trusts that certificate only for the designated test host. No certificate is installed on the machine. Production builds have no test-host override.

```powershell
node --test tests/converter.test.mjs tests/conversion-protection.test.mjs tests/licenses.test.mjs tests/deep-links.test.mjs tests/persistence.test.mjs
node --test tests/transcription-models.test.mjs tests/settings.test.mjs tests/tooltip.test.mjs tests/midi-source-reorder.test.mjs tests/source-health.test.mjs
cargo test --locked -p auto-midi-player --lib deep_link::
cargo test --locked -p auto-midi-player --lib converter::published
node scripts/test-hosted-provider.mjs
```

In a disposable profile, open **Manage models**. Compare the 56 px icon frames with MIDI Sources. Check that the three MuScriptor entries share a logo, dettato has its own icon and the bundled images work offline. Test a missing image, a malformed image and a local manifest with a sibling PNG. Verify that a long row of tags moves the actions above it. Check the file size, installed and draft icons. Reorder with both drag and arrow keys. Select an eye and check that it blinks before the line draws from upper right to lower left. The pupil stays centered. With animations off the eye changes immediately. Restart with one model hidden. Check the order and visibility in Transcribe. Verify **Add Custom** opens the same dialog in both places. Switch between **Published add-on**, **Local model** and **Local API** with the mouse and keyboard. Check that the footer follows the selected tab and that animation speed follows Settings. Cancel without changing the catalog. Selecting a model manually should be silent. Opening a link for a visible model should announce the selection. Try a saved catalog with a failed refresh and one with no saved models. Each should show its own error and recovery controls.

For a real managed download and CPU conversion, stage the desktop worker. Set `AMP_TRANSCRIBER_CATALOG` to a local MuScriptor manifest alongside the pinned Medium file. Then run the command below. The test checks the original hash, serves those weights over loopback, installs into a temporary profile and deletes only the test installation. Allow room for one additional copy of Medium.

```powershell
node scripts/test-hosted-provider.mjs --with-medium
```

The provider counts requests and checks the normalized samples, offsets, settings and job IDs. The selected 440 Hz track arrives alone. Reconnects must leave creation and audio counts unchanged. The suite checks the following cases.

- A model link can select the second entry of a catalog. A missing model ID leaves a new source unsaved. Neither case downloads weights, creates a job or uploads audio.
- A missing or invalid catalog preserves saved entries. Retry contacts only that source. Truncated, incompatible and hash-mismatched downloads leave no managed installation or partial file.
- Cancelling approval, changing the destination or changing the retention terms prevents an upload. During a game pause, replacing the recording with different bytes of the same length and timestamp must prevent even job creation.
- A lost creation reply is resolved by attempt ID. A lost audio reply stops further transfer. A paused job can continue after a restart with the source file missing. A running or completed job recovers the remaining notes from its last saved sequence. Final-only jobs return one score.
- An unavailable service, a mismatched response, a refused pause and an expired job have separate outcomes. An unsupported Stop sends no cancellation. Pending and refused requests preserve the preview. After a lost cancellation reply, lookup confirms the outcome without repeating Stop.

On Windows, the loopback test passed 33 scenarios with `--with-medium --with-dettato`, including CPU transcription in a temporary profile. The generated recording was the only audio input.

Open a [model link](README.md#open-a-model-link) both when AMP is closed and when it is running. A built-in model should be selected without a download. For a new catalog, check the full URL in **Add Custom**, then cancel and verify that **Manage sources** has no new entry. Open two different catalog links together and check that dismissing the first prompt reveals the second URL. Confirm only a catalog you trust.

For a manual check use a trusted test publisher. Open **Models → Add Custom** and try its GitHub URL and direct manifest address separately. Inspect the execution labels, dismiss the upload dialog, then confirm a new upload of your own test recording. Check that a paused job survives restarting AMP, that Check status never prompts for new audio, that Stop waits for confirmation and that a completed review still opens offline. Verify a failed source update in **Manage sources** and compare its model attribution in **About → Licenses → AI Models**. Browser fixtures simulate native commands. They do not exercise a public service.

## Checking desktop packages

Close AMP first. From the project root, use the [build prerequisites](README.md#build-from-the-amp-repository), install the locked pnpm dependencies and run the following checks. Use a machine with a desktop session for the last command. Windows also needs 7-Zip on PATH. Linux CI runs the last command under `xvfb-run -a`.

```sh
pnpm release:docs
pnpm exec tsc --noEmit
pnpm build:frontend
node --test tests/*.test.mjs
cargo test --workspace --lib --locked
cargo test -p amp-core --tests --locked
cargo check --workspace --all-targets --locked
pnpm licenses:generate
pnpm test:licenses
pnpm test:release
node scripts/test-desktop-packages.mjs
```

The package check generates a disposable updater key under `target/desktop-verification`, builds the native formats, reopens each package and starts the extracted application with a temporary data directory. The launcher sets `AMP_SKIP_PROTOCOL_REGISTRATION=1` in the test process so the extracted app leaves the system’s `automidiplayer://` handler alone. It refuses an older build that lacks that option. For an AppImage it invokes `AppRun` from the extraction root so WebKit can find its helper processes. The package check verifies the bundled defaults, documents, host architecture, MuScriptor fallback, CPU availability, instrument list and absence of model weights. Check installed workers separately using the native model package steps above. The Windows check also applies the real ZIP to a temporary portable installation and tests rollback. On macOS the bundle and helper signatures are checked with codesign. The release workflow additionally verifies Windows Authenticode when a certificate is configured. Keep test packages private. Their updater signatures cannot authenticate production releases.

To exercise conversion with an installed Medium file, set `AMP_TRANSCRIBER_CATALOG` to the absolute path of its local manifest, then run `node scripts/test-desktop-packages.mjs --with-medium`. This generates a seven-second piano and percussion recording and uses the worker from each extraction with the Rust desktop service. The test compares live notes to the saved results on CPU and Auto, combines versions, removes the temporary copy of the weights, reopens the draft, switches versions 100 times and parses the resulting MIDI. The user’s original weights stay in place. The test uses Cargo’s offline mode for this step. Cache the Rust test dependencies first.

The [manual native workflow](../../.github/workflows/native-midi.yml) builds the Windows x64 installer and portable ZIP, Linux x64 AppImage and deb, and DMG and updater archives for Apple Silicon and Intel. Enabling **with_medium** explicitly downloads the pinned Default Medium file on each runner for the conversion check. Its terms and attribution are in [the notices](../../THIRD-PARTY-LICENSES.md). The job removes its downloaded file and temporary key. Ordinary build checks run without downloading weights. To compare the five manual C++ notices against the pinned source files locally, build the worker first and set `AMP_VERIFY_TRANSCRIBER_NOTICES=1` when running `pnpm test:licenses`.

### Windows tray and taskbar

With AMP closed, use PowerShell 7.4 or later on an interactive Windows desktop. Pass the path of the extracted executable to [Test-DesktopTray.ps1](Test-DesktopTray.ps1). The test creates an isolated profile, exercises Minimize and Close, and checks that the original window and its WebView2 child return. It checks the child’s own visibility flag because hiding the parent alone can leave the piano roll rendering.

```powershell
$app = 'path\to\extracted\Auto MIDI Player.exe'
./native/transcriber/Test-DesktopTray.ps1 -AppPath $app
./native/transcriber/Test-DesktopTray.ps1 -AppPath $app -Taskbar -Cycles 10
```

The first command uses Minimize to Tray and Close to Tray. A second launch asks the existing instance to show itself. The second command repeats taskbar minimization, a Windows restore request and Close to Tray ten times. Both require the original WebView and a responsive interface after each restore.

### Native playback and performance

Use a quiet machine and record the worker build, hardware, device, thread limit, driver, processing target and sample duration. Run jobs consecutively. The probe below creates a new WAV and refuses to overwrite a file. Use `--seconds 3600` and a second filename for the hour-long run. Set `AMP_PACKAGED_CONVERTER_DIR` to the absolute directory containing the extracted desktop executable and worker. For the Windows installer it is the extraction root. On macOS use the app’s `Contents/MacOS` and on Linux use `usr/bin` inside the extraction.

```powershell
cargo run --locked --release -p amp-core --example transcription_probe -- probe-21.wav --seconds 21
$env:AMP_CONVERTER_PROBE = (Resolve-Path probe-21.wav).Path
$env:AMP_TRANSCRIBER_CATALOG = (Resolve-Path "$env:LOCALAPPDATA/Jed556/AutoMIDIPlayer/Models/MuScriptor/manifest.json").Path
$env:AMP_PROBE_DEVICE = 'auto'
$env:AMP_PROBE_MODE = 'normal'
cargo test --release --locked -p auto-midi-player --lib measure_packaged_converter -- --ignored --nocapture --test-threads=1
```

Choose `cpu`, `auto` or an exact device ID. Use the same file for each device. The ignored test logs timestamped `AMP_PROBE` JSON. The modes are as follows.

| Mode | Measurement |
| --- | --- |
| `baseline` | Listen Mode clock and software preview with no conversion |
| `normal` | Same playback while converting, with full processing duty |
| `paced` | GPU conversion at the 25% target under a simulated focus event |
| `paused` | Interrupt a long GPU pacing wait or active CPU job, wait for automatic unload, play, check that losing game focus leaves the pause intact, then resume |
| `stop` | Stop an active worker and wait for cancellation and saved state |
| `stress` | Three automatic unload and reload cycles, then complete the full file and verify the exported event count |

For Windows memory and GPU samples, pass the PID from the first event to `./native/transcriber/Measure-Converter.ps1 -ProcessId 1234 -OutputFile run.csv` in another terminal. For short runs start the compiled test executable with `Start-Process -PassThru` and give its PID directly to the sampler. Repeat with the desktop PID to include WebView2. Use a fresh filename for each run. The process must stay open during sampling. Windows working sets can include shared pages in more than one process. Private bytes measure committed memory. The GPU columns give dedicated and shared allocations and the busiest engine for the sampled processes. Empty GPU fields mean the counter was unavailable or outside the valid range. The final two columns track the busiest WebView engine and cumulative WebView CPU time in 100 ns ticks. Compare CPU time deltas only while the same processes are alive.

Check the same game scene under the four playback conditions with one fixed graphics preset. Record frame times, visible interruptions and physical output separately. The clock probe uses 20 identical pulses in Listen Mode, plus an independent software preview with a single-block deadline. It never injects input or measures the physical audio driver. Compare note counts and the MIDI digest for the same worker, recording, settings and device. Different backends can produce different predictions.

## Windows x64 measurements

The release worker was built with CPU variants and Vulkan. The test machine ran Windows 10.0.26300 with a Ryzen 7 5800H, 16 logical processors, 32 GB of RAM, integrated Radeon graphics (31.0.21923.11000) and an RTX 3060 Laptop GPU (32.0.16.2147). The Medium file and the eight-thread automatic setting were the same for each run. For this worker, SHA-256 was `fbd497c3e72aa6f6fe02315d5dba4227b45b113e01224a78ee29a4ca84370a44` in both Windows packages.

In the installer and portable ZIP tests each extracted app opened a clean profile without weights. Using the locally installed Medium file, each extracted worker produced two tracks and 31 notes on both CPU and automatic device selection. Reopening the combined draft offline produced the same 356 MIDI bytes. Applying the portable update to a disposable installation and rolling it back both preserved the worker.

### Short clip and recovery

Each 21-second generated clip produced 46 attacks. All completed runs in the table yielded identical MIDI bytes, even after pause and reload. The 99th percentile uses the nearest rank for 40 note-on and note-off events per run. Every event arrived in order, none more than 10 ms late. All 24 preview blocks per run were ready by their 185.76 ms deadlines. The longest block delay across these runs was 12.31 ms. These are software deadlines. No physical key latency or driver underruns were measured.

| Condition | Conversion time | Event lateness p99 | Process + worker peak MiB | Worker peak MiB | Dedicated / shared GPU MiB | Peak worker engine |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Playback alone | — | 1.21 ms | 44 | 0 | 0 / 0 | — |
| CPU | 23.10 s | 4.08 ms | 1,215 | 1,168 | 0 / 1 | 0% |
| NVIDIA Vulkan | 4.50 s | 0.49 ms | 154 | 108 | 1,133 / 14 | 89% |
| NVIDIA Vulkan, 25% duty | 10.14 s | 1.70 ms | 165 | 118 | 1,133 / 14 | 73% |
| AMD Vulkan | 13.94 s | 1.96 ms | 1,203 | 1,157 | 49 / 1,074 | 97% |

The optimized Rust test host uses the packaged worker without WebView2. Times include model preparation and saving after import. The NVIDIA run completed before the entire playback window ended. CPU, GPU and memory values are sampled about once a second. The initial AMD run took 12.46 s and returned one out-of-range GPU reading. The table uses the repeat with valid readings. A processing-time target allows short periods of high GPU activity.

| Automatic playback pause | Request to unload | Resume to running | Stop in a separate run | Event lateness p99 while unloaded |
| --- | ---: | ---: | ---: | ---: |
| CPU | 3.430 s | 1.689 s | 0.153 s | 1.28 ms |
| NVIDIA Vulkan | 0.165 s | 2.284 s | 0.200 s | 3.12 ms |
| AMD Vulkan | 0.208 s | 3.147 s | 1.287 s | 2.79 ms |

For both GPUs, pause interrupted a 1% duty wait. The CPU finished an active step before unloading. Moving focus away from the simulated game left the pause in place. While paused, all three runs showed a 47 MiB test host, no worker, zero worker graphics allocations and unchanged preview progress. The test uses zero idle delay to measure just the reload, with the default five-minute delay covered separately by controlled clocks.

### Packaged interface

A fresh profile opened a generated 60-second stereo recording using the native Windows dialog. The test paused and resumed three times, hid AMP to the tray while paused, during conversion and during review, then reopened it through the single-instance handler. Each restore reused the original process. The review showed 129 notes. **Export MIDI** and **Add to Songs** wrote the same 1,109 bytes as the uninterrupted desktop run. The peak simultaneous working set was 893 MiB with at most one worker and six WebView2 processes. Individual peaks were 149 MiB for AMP, 321 MiB for the worker and 445 MiB across WebView2. Dedicated and shared graphics allocations peaked at 1,248 and 20 MiB respectively. These measurements include accessibility automation and a concurrent build.

The installer payload also completed the 60-second recording in the tray. A separate run paused at 30.77%, exited through **Close** with Close to Tray disabled, then restarted in the same profile. **Continue** resumed the same version at the saved fraction. Both tests reproduced the uninterrupted 1,109-byte file through both save actions, with 129 note attacks and releases.

Opening the completed draft in another profile with no weights restored all 129 notes. In MIDI-only mode the transport advanced, its accessible label changed to **Pause** and pausing held the position and restored the **Play** label. The check used muted output. The packaged **About → Licenses → AI Models** section listed Small, Medium and Large, and opening Medium displayed its terms. The **MIDI Transcription** settings showed a five-minute delay and a 25% processing target. The delay uses the same time fields as scheduled playback in Instruments.

In another test the 21-second clip produced two separate 46-note versions. Clearing **Save** for V1 disabled both destinations. V2 started with its track selected. After reopening the draft offline in the portable app and switching 20 times, each version kept its own selection. Combining the two tracks created V3 with both tracks selected. Excluding the first gave a 442-byte file with 46 attacks and 46 releases in both destinations. The original versions retained their selections.

Reopening V3 with its selected track muted and set to 27% preview volume gave the same saved bytes. With a custom MIDI folder configured, **Add to Songs** wrote there when the download toggle was on and to the profile’s `MIDIs` directory when it was off. Both runs checked that the other destination remained empty.

### Switching completed versions

The portable app switched between V1 and V2 100 times in one session with no weights installed. All 100 changes showed 46 notes and the expected **Save** and **Export MIDI** states. During switching, AMP stayed at 112–113 MiB, there were six WebView2 processes and the sampler saw no worker. The WebView2 working set peaked at 565 MiB and settled at 526 MiB after a 30-second rest. Combined private memory peaked at 528 MiB and dropped to 473 MiB.

Another session switched versions in three groups of 40 with MIDI playback during the first three changes of each group. Pausing held the position at 0:04, 0:07 and 0:11. With the accessibility harness reading the whole interface at each step, idle WebView2 working sets rose from 488 to 548 to 578 MiB. The measurement does not establish whether that increase came from the app or from accessibility inspection.

For a repeat with playback idle, the harness queried only the version and save controls. It allowed 400 ms on each side of selection and 35 seconds of rest per group. All 200 switches kept the correct version and Save choice. The table shows medians over the last ten seconds of each rest. No sampled switch spawned a worker. Memory stabilized after warm-up in this test.

| Cumulative switches | AMP MiB | WebView2 MiB | Combined private MiB |
| ---: | ---: | ---: | ---: |
| 40 | 111 | 446 | 391 |
| 80 | 111 | 482 | 436 |
| 120 | 111 | 488 | 442 |
| 160 | 111 | 490 | 437 |
| 200 | 112 | 487 | 431 |

A separate Chromium test used the production renderer with simulated desktop responses. It made 200 direct selections and then exercised the dropdown. A burst of clicks 45 ms apart temporarily retained cancelled animations. With 310–330 ms between actions, the last 100 dropdown changes held at 482 page elements, 2,471 DOM nodes and 377 listeners after garbage collection. These counts describe the fixture and its browser. They cannot establish system-wide memory use or physical playback behavior.

### Minimized playback

The Windows checks exposed a hidden rendering issue. Hiding the main window left the WebView2 controller marked visible. The desktop app now changes both states together. Tests check the WebView’s own visibility flag and confirm that the original window returns. A second issue could hide the window again if a delayed session save finished just after restore. AMP now recognizes a close it already handled. The installer payload passed ten taskbar restores and ten Close to Tray restores in succession, retaining the same window and child WebView. The portable app passed a separate sequence of twelve rapid restores, alternating taskbar and Close to Tray.

A 60-second completed version played in MIDI-only mode with output muted and no weights. With the fix, the playhead advanced from 0:03 to 0:21 across both the tray test and the taskbar test and then held steady after Pause.

| MIDI playback | Sample interval | WebView2 CPU seconds | Samples with WebView GPU activity | Peak WebView engine |
| --- | ---: | ---: | ---: | ---: |
| Taskbar before fix | 11.42 s | 23.27 | 9 of 9 | 12% |
| Taskbar after fix | 11.44 s | 0.14 | 0 of 11 | 0% |
| Tray after fix | 11.85 s | 0.14 | 0 of 12 | 0% |

CPU time sums all six WebView2 processes and can exceed wall time. Intervals exclude the first second after hiding and the last two seconds before the restore check. The runs used accessibility automation and took place during other build or test activity. The measurements describe this machine and this recording.

### Graphics contention

To compare processing modes without a running game, a local offscreen Direct3D 11 workload on the same NVIDIA adapter rendered a 1280 × 720 road scene at a 60 Hz target. Each four-second loop used the same moving camera, nine samples per pixel and a GPU completion query before the next frame. A pixel readback checked that the scene rendered. Three runs per condition used different ordering. Results pool the frame intervals and use nearest-rank percentiles. Each conversion processed the same 60-second recording, with the four-second measurement starting at the first confirmed batch or after unload. GPU memory below covers the AMP test host and worker during that interval.

| Condition | Frames | Median | p99 | Frames over 25 ms | Dedicated / shared MiB | Median conversion |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Playback alone | 704 | 17.04 ms | 18.17 ms | 0 | 0 / 0 | — |
| Full speed | 685 | 17.06 ms | 30.02 ms | 11 | 1,389 / 20 | 9.17 s |
| 25% processing target | 703 | 17.04 ms | 19.53 ms | 0 | 1,133 / 14 | 24.93 s |
| Paused and unloaded | 705 | 17.03 ms | 17.95 ms | 0 | 0 / 0 | 16.65 s including pause and reload |

All nine conversions returned the same 129-note MIDI. Three full-speed frames took over 33.33 ms. The 25% target reduced contention in this scene while extending the conversion. Individual GPU engine samples still reached 85% with pacing. The twelve runs delivered all 480 playback events and met all 288 software buffer deadlines. The renderer was offscreen, so visible stutters, actual game input and game frame times remain unverified.

### Long recording

The one-hour generated stereo WAV was 635,040,044 bytes. The optimized desktop service and the portable package’s NVIDIA worker finished in 354.31 seconds, including three automatic unloads, one-second waits and reloads. The unloads took 0.53–0.75 s and the resumes 10.15–10.73 s. An unloaded worker must re-read and verify the linked source before continuing from its model checkpoint. The MIDI parser counted all 7,716 saved note attacks and releases.

The 352 samples showed at most one worker. Combined working sets peaked at 912 MiB, including an 863 MiB worker peak during startup. GPU allocations stabilized at 1,389 MiB dedicated and 22 MiB shared. The test host grew from 48.5 to 50.2 MiB while accumulating the score. From 80 seconds onward the median worker working set was 390 MiB, with a 90th percentile of 393 MiB and a peak of 418 MiB. The measured host and worker do not include the desktop interface.

With the desktop interface open, the same one-hour recording took 345.57 s before the WebView visibility fix and 334.78 s after it, from **Convert** to an enabled **Export MIDI** button. Each run included four 22-second stretches in the tray. The saved scores matched byte for byte. The completed draft had no remaining checkpoints. Reopening it without the model produced identical 61,807-byte files from both save actions, with all 7,716 attacks paired with releases.

| Background conversion | Total sampled time | WebView2 CPU seconds | Samples with WebView GPU activity | Peak WebView engine |
| --- | ---: | ---: | ---: | ---: |
| Before fix | 73.33 s | 6.83 | 35 of 76 | 28% |
| After fix | 72.91 s | 0.61 | 0 of 76 | 0% |

The same sampling exclusions as the minimized playback test apply. The worker continued processing while hidden and its busiest engine reached 92%. The 331 conversion samples after the fix showed at most one worker and six WebView2 processes. The simultaneous working set peaked at 1,081 MiB, with separate peaks of 139 MiB in AMP, 534 MiB in the worker and 493 MiB in WebView2. Peak private bytes were 2,151 MiB. Graphics allocations peaked at 1,486 MiB dedicated and 26 MiB shared. After the last restore, AMP held at 137–139 MiB and the worker at 406–414 MiB. WebView2 rose from 429 to 488 MiB while the visible score grew and the test polled accessibility controls. This run alone cannot distinguish retained preview data from growth of the score and test overhead.

A final portable run finished while hidden after alternating **Minimize** and **Close** with both tray options enabled. The test observed the saved result 333.85 s after **Convert**, polling at 1.4-second intervals. During MIDI-only preview the playhead advanced from 0:03 to 0:21 across a tray restore while the visible note count advanced from 2,838 to 3,288. Pausing playback kept the worker running. The final MIDI from both save destinations matched the offline export exactly.

The last 176 s in the tray contained 171 samples after the same transition exclusions. The six WebView2 processes used a combined 1.39 CPU seconds, with no measured WebView GPU activity. WebView2 stayed at 433–437 MiB during the last two thirds of that interval. The worker peaked at 93% on its busiest GPU engine. Over the whole conversion, at most one worker and seven WebView2 processes appeared at a time. Peak simultaneous working set was 1,091 MiB. Peak private bytes were 2,214 MiB and graphics allocations peaked at 1,512 MiB dedicated and 27 MiB shared.

## Linux x64 package checks

The AppImage and deb were built and tested on Ubuntu 24.04 x64 in a disposable WSL2 environment with a virtual X11 display. The worker included CPU variants and Vulkan. The isolated session exposed no usable accelerated device, so **Automatic** selected CPU. These checks used extracted packages and fresh data directories. The AppImage was started through its bundled `AppRun` launcher.

Both clean profiles opened without weights. With the existing Medium file supplied locally, both package checks produced 31 notes on two tracks in CPU and Automatic modes. The offline combined version still had 31 notes and exported 356 MIDI bytes. Each check included 100 version switches. One run overlapped a Windows release build and took 269.53 seconds for the full two-conversion test, including setup, review and verification. Measure individual conversions on an otherwise idle machine.

The shared Play button draws its triangle and bars with SVG path attributes. WebKitGTK could not display the earlier CSS-only paths. A renderer check sampled the Converter button after actual animation frames in Chromium and WebKitGTK. Both halves moved through intermediate shapes in both directions and returned to the triangle after a rapid reversal. Disabling animations switched both paths immediately.

### Desktop conversion and memory

Each extracted desktop app opened the same seven-second stereo WAV with **Open Audio**. The measurements ran one at a time with automatic CPU settings. Both showed 16 drum hits and 15 notes labeled Acoustic Guitar for the generated piano part. The automatic instrument label was incorrect. The instrument targeting check above used explicit piano selection. **Export MIDI** and **Add to Songs** produced identical 360-byte files in both packages. These are the direct UI exports from one version. The 356-byte result above comes from combining two versions in the service test.

| Package | Elapsed | Samples | AMP | Worker | WebKit | Total RSS | Private | Shared | Total PSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| AppImage | 26.4 s | 59 | 268 | 1,195 | 575 | 2,019 | 1,696 | 329 | 1,806 |
| deb | 14.5 s | 32 | 266 | 1,195 | 559 | 2,019 | 1,694 | 330 | 1,801 |

Time runs from **Convert** to an enabled **Export MIDI** button, including accessibility polling. These are single observations on a virtual machine. Compare repeated runs on the intended hardware before drawing conclusions about speed.

All memory columns are peaks in MiB. The sampler walked the desktop process tree at roughly 0.4-second intervals and saw at most one worker and two WebKit processes. AMP, worker and WebKit columns show each group's resident set size. Total RSS is the largest simultaneous sum and can count shared memory more than once. Private and shared pages come from `/proc/<pid>/smaps_rollup`. Proportional set size (PSS) apportions shared pages across processes. Individual peaks need not coincide.

### Progressive playback

A separate 28-second recording ran in the deb with two CPU threads. At 43 available notes, the test paused conversion and started the midpoint mix. Both sources stopped together at the 9.8-second boundary. **Continue** resumed transcription and made more notes available. The virtual output remained silent for the full 12.83-second observation until the next **Play**. MIDI-only playback then produced a signal. The run took 113.19 seconds including the deliberate pause and playback checks. Peak PSS was 1,865 MiB across 247 samples. Reprocessing the identical WAV with the same two-thread limit and no pause took 57.39 seconds, with a peak PSS of 1,829 MiB. The two saved scores were byte-for-byte identical, including the timing and velocities of 61 drum hits and 66 melodic notes. Both runs removed all checkpoint files. The uninterrupted run produced matching 1,179-byte exports in both destinations.

### Offline preview

Both packages reopened the same completed seven-second draft without a model installed. The linked WAV was still available. The test set master volume to 65%, used the two mix buttons and the midpoint of the slider, and paused each preview. A private PulseAudio null sink captured the application's stereo output at 44.1 kHz and 16 bits. Both packages produced distinct output at all three settings and silence while paused.

| Package | Original peak | MIDI peak | Midpoint peak | Paused peak across all three |
| --- | ---: | ---: | ---: | ---: |
| AppImage | −6.1 dBFS | −12.1 dBFS | −9.6 dBFS | 0 PCM counts |
| deb | −6.1 dBFS | −12.1 dBFS | −9.5 dBFS | 0 PCM counts |

The pause measurements started after 0.8 seconds of settling and covered about 1.2 seconds each. They verify silence after pausing. They cannot establish physical output latency or hardware underruns. The AppImage logged a missing GStreamer `appsink` element in this environment. Converter uses native audio and its output passed the same checks as the deb.

## Remaining platform and release checks

The [CPU kit workflow](../../.github/workflows/transcription.yml) covers a malformed-weight smoke test on each platform. The [native workflow](../../.github/workflows/native-midi.yml) has the package checks above. The Windows and Linux tests used disposable updater keys. Installation on a clean machine, macOS on Intel and Apple Silicon, Metal, native Linux graphics including Wayland and production certificate signing remain unverified. No release was published. The companion repositories test their release logic using temporary Git histories and a simulated release service.

Use an isolated test account or disposable machine for the following release checks.

1. Install or unpack the platform package on a clean profile. Open **Transcription → Models** and verify Medium is selected without a download. Check **About → Licenses → AI Models** for each model, including the attribution and complete terms. Install a model, disconnect the network and open a recording you are authorized to transcribe.
2. Toggle **Song** and **MIDI** beside the waveform. Check that the accent color matches the visible sources and the mix stays unchanged. Try each mix endpoint in the bottom player. Narrow the window and check the waveform and music note icons. Switch tabs and back to verify the pedal, key and transpose controls trade places with the mixer while speed and volume stay available. Pause conversion, exit AMP and reopen the draft. Continue, select a version beside **Models**, combine tracks from two versions, disable Save on one track and compare the exported file to **Add to Songs**. Verify that only selected notes were saved, with the original velocities intact. Repeat with a custom MIDI folder.
3. Set **Always ask** for pausable models and trigger the Play hotkey while the game has focus. Verify AMP comes forward and holds output until a choice. Repeat for a provider that cannot pause. Check **Remember my choice** updates only the corresponding dropdown in both settings views. Verify the timer cannot end a manual pause.
4. Enable live MIDI output, hold a mapped key and switch focus back to AMP. Check for a stuck or missed note. Release the key, play again during the countdown, then wait through the configured delay. Repeat with runs of in-game song playback. Check the actual tray menu and physical audio device, and record late input, hardware underruns and visible frame interruptions.
5. On each available GPU repeat the same game scene with the converter idle, running at full speed, paced and paused with the model unloaded. Use the same saved scene, frame limiter and graphics settings. Record the scene duration, driver, CPU and GPU memory, median and p99 frame times and conversion time. Keep measurements for each hardware configuration separate.
6. While a progressive transcription runs, unlock the playhead and press **Play** before the first batch. During verification, check that **Verifying** stays visible beside the percentage even when playback is waiting. Narrow the window and confirm that hovering over the status opens no tooltip. Check that the waveform line stays aligned with the piano-roll triangle. Watch new MIDI bars and their matching notes grow together from left to right, including across eight-second waveform boundaries. Seek to the dashed line. The preview should wait without resizing the roll, then continue from the same position when more MIDI is ready. Repeat on another tab and press **Pause** on the small preview button during the wait. Check that later batches leave playback paused.
7. Lock the playhead and play through a dense section at 100% and 125% display scaling. Watch the gaps between waveform bars as they scroll. They should retain steady contrast in Song, MIDI and split views. Unlock the playhead and check that the bars stay still as the playhead moves.
