# Audio-to-MIDI transcription

## Transcription on desktop

Choose **Transcribe** below Studio, then **Open Audio**, or drop recordings anywhere in AMP. Mixed drops send MIDI and Guitar Pro files to Songs and preserve the target playlist. Each supported recording opens as a linked draft. Keep the source file available at its original path.

AMP includes an offline model catalog and a bundled MuScriptor fallback for linked GGUF files and older installations. The first download installs the selected weights and a signed worker for your platform. After installation, recordings stay on your device and both default add-ons work offline. Use recordings you own or have permission to transcribe. See **About → Licenses → AI Models** for the noncommercial MuScriptor terms and the Apache 2.0 notice for dettato.

The desktop decoder accepts MP3, WAV, AIFF, FLAC, Ogg Vorbis, Ogg Opus, AAC, M4A (AAC or ALAC) and WebM with Vorbis or Opus audio. WebM video frames are skipped. Opening a file never starts inference.

Open **Models** to choose **MuScriptor Small**, **MuScriptor Medium**, **MuScriptor Large** or **dettato**. AMP starts with **dettato** selected when it is visible. Opening the page checks the catalogs without downloading model files. Click the download icon to install a model or the trash icon to remove a managed installation. **Download & Transcribe** installs the selected model and starts transcribing. If already installed, choose **Transcribe**. Leave automatic instrument detection on or select instruments from the installed worker’s list. The native job continues when you leave the page.

| Model | Audio sent to the worker | Review and controls |
| --- | --- | --- |
| MuScriptor Small, Medium and Large | 16 kHz mono | Listen as notes arrive. Pause, continue across restarts or stop the job. |
| [dettato](https://github.com/kobimusic/dettato) | 44.1 kHz mono | Review all tracks together at completion. Stop is available during transcription. |

For drum detection with dettato, use a recording made at **40 kHz or higher**. AMP passes the original decoded sample rate along with the resampled audio so the worker can skip the drum model for lower-rate recordings. Pitched instruments still work.

On your first visit, the **Local AI transcription** dialog lets you check **Model requirements** or open **MIDI Transcription** settings. **Auto** uses a compatible GPU when available and the CPU otherwise. Click **Proceed** to continue. To see the reminder once per session, uncheck **Never show this again** first. You can turn it back on in **Settings → Alerts**.

**Settings → MIDI Transcription → Preload models when opening audio** is on by default. AMP can load the selected local model while it prepares the waveform. Click **Transcribe** whenever you’re ready. A click during loading uses the work already in progress.

Reopening unfinished work prepares the saved model revision and processing device for **Continue**. Completed versions open for review. Preloading never downloads weights, contacts a provider or sends the recording to the worker. An unused preload expires after one minute. Leaving Transcription, changing the selected model or turning off preloading releases it sooner.

### Pause, continue and recover a draft

For a model that supports pausing, use **Pause** beside the model picker. The player’s **Pause** button only pauses listening. MuScriptor keeps the notes already shown and interrupts the unfinished section. **Continue** picks up from the last saved update, or from the beginning if you paused before the first update. A manual pause stays paused until you continue it, even after starting AMP again.

- AMP runs one transcription at a time. You can browse any draft while another runs. To switch jobs, choose whether to pause the current version or return to it. A job without recovery needs to stop before another can start. **Stop** discards the unfinished result after confirmation. Earlier versions keep their notes and Save selections.
- After an interruption, select the draft and version and choose **Continue**. AMP may redo an incomplete step. You can start a **New version** with different settings and keep the existing one.
- **Locate File** reconnects a moved recording by comparing its contents. If the recording is different, you can open it as a new draft. Missing audio, weights or an incompatible worker leave previously saved MIDI available for preview. Saving or combining tracks requires a completed version.
- Continuing uses the saved model revision, instrument selection and processing device preference. A new CPU limit applies on Continue. If the model is missing and its exact revision is still listed, you can download it and continue. New transcriptions use the current installation. AMP keeps older managed weights while any unfinished draft still needs them. If a draft cannot be read, cleanup waits.

### Start the next transcription faster

Under **Settings → MIDI Transcription → How long should models stay loaded?**, choose how long to keep the last local model in memory. Reusing it avoids loading the weights again. Large models can occupy several GB of RAM or GPU memory.

- **Adaptive** is the default. AMP keeps the model while the Transcription page is visible or you are listening to its MIDI output. After one minute away with no MIDI preview, AMP unloads it. Returning or resuming the preview resets the timer. Listening to the original recording alone does not keep the model loaded.
- **Unload immediately** releases the model after completion or once a manual pause is safely saved.
- **Custom duration** uses hours, minutes and seconds. Changing it also updates the deadline for a model already waiting. The clock starts at completion or the confirmed pause.

AMP keeps at most one idle local model. After a transcription, choosing a different model gives you up to 10 seconds to switch back and reuse the previous one. If a job is running, it finishes on its original model before those 10 seconds begin. Starting a new transcription with another model skips the wait. An earlier unload deadline, a processing device change, a game, live MIDI or low memory can release an idle model sooner. Downloaded weights stay on disk. Provider services manage their own memory.

Opening Transcription checks the selected installed model in the background and caches the available processors for up to five minutes. A file change invalidates the corresponding check. Import prepares mono audio for the first recording in a batch while building its waveform. AMP holds up to 32 MiB of prepared audio in memory for five minutes after its last use. Longer recordings use streaming input. Drafts still link to the original file. These steps never start transcription or upload audio.

### Protect game playback

**Settings → MIDI Transcription** controls what happens when an in-game song starts or you enable live MIDI for a game. The two action lists also appear in **Settings → Alerts**. Both pages edit the same preferences.

- Both action lists default to **Always ask**. **Pause transcription** is available for models that support pausing. **Keep transcribing** lets AMP keep working in the background. **Stop transcription** waits for the worker to stop before game output begins. Disable **Protect game playback** to bypass both choices without clearing them.
- With **Always ask**, AMP brings the window forward and holds output, even for a Play hotkey pressed in the game. **Remember my choice** saves the action only for models with the same pause capability. Cancelling leaves the preference unchanged.
- Live MIDI resolves the choice when you enable output. A pause begins on the first mapped note. Starting a transcription while live output is enabled also checks the choice. Listening through speakers alone does not trigger protection.
- The default delay before transcription resumes is **00:02:00**. Song rests count as playback. A held key delays the countdown and another mapped note resets it. The desktop service keeps time while AMP is minimized or in the tray.
- A focused game normally throttles local GPU transcription to a 25% processing-time target. Short GPU spikes are possible. **Pause and unload if supported** releases the model until focus moves away and any playback delay ends. If the model cannot pause and resume, AMP continues at the configured background speed. On Wayland, enable background pacing to use AMP’s own window focus instead. CPU jobs are unaffected by GPU pacing.
- Automatic pauses free the local worker after its progress is safe. A manual pause follows the model duration above and always waits for **Continue**. The playback resume timer is separate.

### Listen during transcription

With a progressive model, the piano roll adds notes as the model confirms them. A dashed line marks how far you can play the MIDI. Your playback position can move independently of this limit, even during silence.

On **Transcribe**, the bottom player shows the status, percentage and elapsed time under the recording name. The **Transcribing** badge identifies the active version. The page header shows warnings and **Locate File** when needed.

Press **Play** even before the first batch is ready. When the mix includes MIDI, both sources wait together at the dashed line and resume from there as soon as the next section is ready. Press **Pause** while waiting to cancel automatic playback. Transcription keeps running.

Choose **Song** at the left end of the mix slider in the bottom player to listen ahead. If you switch back to MIDI or seek beyond the dashed line, playback waits for transcription to reach your position. You can also seek back into the available section.

On other pages, hover over the progress ring beside **Auto MIDI Player** for details or click it to return to the active transcription. You can keep listening to a different version while AMP finishes transcribing. For a model that returns one final result, only the original recording is available until then.

When the first notes appear, the right sidebar opens **Tracks**. You can switch back to **Instruments** without the next batch of notes changing your tab.

**Mute** silences a track and hides its notes from the piano roll and timeline. **Solo** does the same for all other instruments, including those detected later. Turn off Solo to restore the previous mix. The track cards stay available, and **Save** still controls which parts go into the MIDI.

Some models report 100% before delivering the last notes. Save, export and combine become available for the new version once AMP has validated and stored it.

### Review a completed version

Choose a version to the right of **Models** below the piano roll. Use AMP’s play, pause and volume controls. Seek with the waveform, piano roll or lower timeline.

On **Transcription**, the bottom player replaces pedal, key and transpose controls with the mix slider. Click **Song** or **MIDI** at either end to hear that source alone, or drag between them. In narrow windows, a waveform icon represents **Song** and a music note represents **MIDI**. The initial mix is 50/50. If only one source is available, the slider shows that source and remembers your blend for when both are available again.

Use the **Playback speed** menu or speed shortcuts to listen at 0.1× to 4×. Song and MIDI stay together at their original pitch. Each version remembers its own speed and starts with the recording’s preview speed, which defaults to 1×. Leaving **Transcription** returns the speed control to the active library song. Preview speed leaves the transcription process and exported MIDI unchanged.

The **Song** and **MIDI** buttons to the left of the waveform control what you see without changing the mix. The accent color marks visible sources. With both on, a thin gap separates the recording above from the synthesized MIDI below. Turning off the last visible waveform switches to the other one.

As each section loads, bars grow from the center in a left-to-right sweep. New MIDI bars and their matching piano roll notes grow together using your animation timing in Settings. If the waveform takes more than a second to load, the notes appear on their own. Playback continues independently.

On narrow windows, opening **Tracks** or **Instruments** folds the left navigation drawer, just as in Studio. Close the right sidebar to restore the drawer's previous width, or expand the drawer to fold the right sidebar.

During transcription preview, **Previous** jumps to the start and **Next** stops at the end. **Loop** repeats the recording only when playback reaches the end of the song. It switches off when you leave Transcription. Previews use Listen Mode with Shuffle and Autoplay off. Your library playback settings stay unchanged.

When you switch tabs, the main **Play** button and the Space shortcut control your library song again. The seek bar follows the transcription preview while it plays. The small green button beside **Play** stays visible while you scrub or wait for more MIDI. Click it to pause the preview. The button then disappears. Return to **Transcription** and press **Play** to resume. A Discovery preview takes over the small button if you start one.

Each transcription adds a version. Switch versions at the same playback position. In **Tracks**, adjust volume, mute or solo to audition parts. Each green Save icon includes that track in the output, even at zero volume. All tracks start enabled. The choices stay with each version. Select at least one track to save.

Click **Combine** in **Tracks** to expand the completed versions of the same recording. The piano roll and timeline show their notes together. Click a track name to highlight it. Volume, mute and solo work across versions during this preview.

Combine starts with each version’s **Save** choices. Keep tracks from at least two versions selected, such as the piano from V1 and the bass and drums from V2. Click **Combine** at the bottom to create a version with its own copy of those notes, or **Cancel** to return to the original mix and Save choices. Neither action changes the source versions. You can remove them later. Combining uses no model and keeps the same recording link.

### Save the displayed version

- **Add to Songs** imports the MIDI into your library. **Save downloads and transcriptions to the MIDI library folder** also controls Discovery downloads. With the setting off or the folder unset, AMP uses `MIDIs` in app data. If a chosen folder is unavailable, restore it or choose another one and retry. If Songs already has the same MIDI, use **Show in Songs** to find it.
- **Export MIDI** opens a file picker so you can save a separate file. Export skips the library import. A later scan can still pick up a file saved in a watched folder.
- For a name conflict, **Keep both** adds a number to the new file. Cancel to return to the draft without writing. When more than 15 melodic instruments sound at once, review your selection or allow some instruments to share a channel. AMP keeps all selected tracks and notes, reserving channel 10 for drums.

### Models and processing

- **About → Licenses → AI Models** lists the attribution, source and full terms for each default model, even offline.
- **Settings → MIDI Transcription** controls the processing device and CPU thread limit. Auto uses half the available logical processors, with a minimum of one. Manual thread counts are capped at the current machine's capacity.
- **Settings → Storage → Delete Models** shows how much space you can free before you confirm. AMP removes downloaded models and keeps drafts, manually added files and models needed for unfinished transcriptions. The storage chart includes everything in the Models folder, so some usage can remain.
- AMP stores the two catalogs independently under `Models/MuScriptor/` and `Models/dettato/`. Each contains a `manifest.json` and the engine’s installed files. When the MuScriptor folder is absent, AMP moves a previous `Models/Default/` installation into it. The three MuScriptor sizes share a worker. A catalog refresh fetches only metadata and keeps the previous catalog on failure.
- By default, AMP checks both built-in catalogs and any published model add-ons every time you open **Transcription**. Under **Settings → MIDI Transcription → Model catalog refresh interval**, you can also choose every 10 minutes, hourly, daily, weekly or **Manual only**. If the interval expires while the page is open, AMP waits until your next visit.
- Each catalog starts its own wait after a successful check. If a check fails, AMP retries that catalog the next time you open **Transcription**, unless you selected **Manual only**. Use **Models → Refresh now** to check immediately with any setting.
- AMP checks the size and SHA-256 of the weights, the worker ZIP and the extracted worker. A downloaded worker must be signed by a trusted publisher. AMP verifies the executable again before launch. It keeps revisions referenced by unfinished transcriptions. A matching file copied under its original catalog filename is verified in the background and stays user-managed.

### Manage the model dropdown

Open **Settings → Transcription Models** or choose **Manage models** in the Transcribe dropdown. Drag a handle or focus it and press **↑** or **↓**. Select the eye beside a model to hide it from the dropdown. Select the crossed-out eye to show it again. Its files, source and existing drafts stay available. If you hide the selected model, AMP selects the first visible one. You can still open **Manage models** or **Add Custom** when every model is hidden.

**Official** marks models supplied by AMP’s built-in catalogs. Other sources are marked **Custom**. If an update fails, the affected rows show the error and whether AMP is using a saved catalog. A source that has never loaded appears separately with options to retry or remove it. Removing a source affects all of its models. The trash button removes an individual AMP download. It stays disabled while a draft uses the model. Files you supplied yourself have no trash button.

The Settings list shows one icon per source, shared by all its models. The size shows the download or installed size. A checkmark indicates **Installed** and the Edit pencil indicates **In use by a draft**. AMP keeps thumbnails out of the Transcribe menu.

To provide a source image, put a PNG, JPEG or WebP file up to 64 KiB in your add-on’s `assets/` folder. Set `"icon": "icon.png"` at the top level of `catalog.json`. The build embeds the image as a base64 data URL in `manifest.json`. A local folder can instead name an image next to its manifest. A hosted or loopback response must embed the image. AMP never fetches a separate image URL. A missing or unreadable icon falls back to the source symbol and has no effect on the installed weights.

### Local model add-ons

Open **Add Custom** from **Settings → Transcription Models** or **Transcribe → Models**. Select **Published add-on** to enter a repository or manifest URL, **Local model** to choose a file or folder, or **Local API** to connect to a running service. The action buttons follow the selected tab. Choose the model you want and press **Transcribe** when ready.

- **Choose file** links a standalone MuScriptor v1 GGUF or a JSON manifest. **Choose folder** opens its `manifest.json`. File entries name weights alongside the manifest. AMP checks compatibility, size and the declared SHA-256. A standalone GGUF gets a fingerprint on first use. AMP uses its bundled MuScriptor worker for linked GGUF files.
- **Local API** connects to a program you start and trust. Enter a loopback address such as `http://127.0.0.1:8765`. AMP reads the service manifest. A local manifest can also list a service. Select its model and confirm the displayed address to connect. A changed address needs fresh approval. AMP never executes a command from a manifest.
- AMP looks for JSON manifests and GGUF files in `Models` and add-on folders one level below it. Use **Settings → Locations → Transcription Models → Open Models Folder**. Each time you open **Transcription** or **Settings**, AMP rescans files and checks approved local services regardless of the catalog refresh interval. **Refresh now** also retries unavailable sources. No audio is sent during discovery. When you choose **Transcribe** or **Continue** for a local service, AMP sends mono audio at the requested sample rate and job settings to that program. It receives no file paths or song library.
- **Remove** unlinks the add-on and all its entries. It leaves the original files, completed reviews and the provider process intact. Link a removed file again with Add Custom. Resolve unfinished recoverable transcriptions before removing their add-on. Only a managed download has a trash action. Available model attribution appears under **About → Licenses → AI Models**.
- A service can supply progressive notes or return a complete score. Pause, Stop, restart and instrument targeting are separate capabilities. After a restart, a compatible draft waits for **Continue**. Reopen it with the same recording, provider and model revision. A live-only preview may remain playable after an error even when the model cannot continue. A service manages its own CPU and GPU. AMP keeps the job connected while you switch views or minimize the window.

The companion `amp-model-template` repository includes `PROVIDER.md`, the schema, and a dependency-free local service. Run `npm run example` there and connect to `http://127.0.0.1:8765`. From a second terminal run `npm run example:audio` to create the test tone. Open the generated WAV to compare **Pitch · Progressive** and **Pitch · Final only**. These examples demonstrate control and timing with a simple detector. Use MuScriptor or dettato for multi-instrument transcription.

<a id="published-models-and-hosted-conversion"></a>

### Published models and hosted transcription

Choose **Add Custom** in **Settings → Transcription Models** or **Transcribe → Models** and enter the public HTTPS URL of a manifest or a GitHub repository. AMP looks for the repository’s [latest release attachment](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases) named `manifest.json`. Add only publishers you trust. A single catalog can list downloadable models and hosted services.

- **On this device** runs locally. AMP installs the selected weights and trusted platform worker in a separate folder for each source under `Models/Published`. The trash button removes a managed installation. An unfinished transcription keeps the revision it needs.
- **Hosted** shows the service host. Choosing **Transcribe** opens a confirmation with the recording, model, publisher, HTTPS destination and any supplied privacy and retention terms. Closing the dialog or choosing Cancel leaves the audio on your device. AMP asks again for every new upload. Recheck the destination when a catalog changes. Terms describe the publisher’s practices.
- **Upload & Transcribe** sends transcription settings and the selected audio track as 16 kHz mono samples. File paths, video, other audio tracks and other drafts stay on your device. Local CPU and GPU settings do not control a hosted service. The service determines which controls and instrument choices are available.
- **Manage sources** shows the saved catalog and any update error. Use **Retry** to recheck one source or **Refresh now** for all sources. AMP checks provider availability on every visit, even when the catalog is cached. Discovery and download requests never upload audio.
- Removing an approved source stops its checks and hides its models. It preserves downloaded files and completed results. Remove unwanted downloads before unlinking the source. An unfinished job must be resolved or explicitly discarded before unlinking. Model licenses and notices appear under **About → Licenses → AI Models**.

#### Open a model link

A model link opens **Transcription**. For a new catalog, **Add Custom** shows the full manifest URL and any requested model ID. Choose **Add source** to fetch and save the catalog or **Cancel** to leave it alone. AMP selects a matching built-in or previously added model and shows its name in a notification. Manual selection is silent. A link to a hidden model offers **Manage models** and leaves the current selection unchanged. Opening a link never downloads weights, installs a worker, starts a transcription or uploads audio.

Launch AMP once to register the URL handler. Try either of these links to select MuScriptor Large or dettato.

```text
automidiplayer://add-model?url=https%3A%2F%2Fgithub.com%2FJed556%2Famp-model-muscriptor&model=large
automidiplayer://add-model?url=https%3A%2F%2Fgithub.com%2FJed556%2Famp-model-dettato
```

To share a catalog, URL-encode its public HTTPS manifest or GitHub repository address in `url`. Omit `model` to select the catalog’s default, or set it to a model ID from that catalog. Use **Add Custom** directly for local files, folders and services.

#### After an interruption

Open the draft and select the version. AMP asks the original service for its job status using the saved job ID or the attempt ID if the first reply was lost. **Check status** repeats this lookup. An unreachable service leaves the status unknown. Confirmed notes remain available. AMP never submits a replacement job during recovery.

**Running** jobs resume reporting progress from the last saved update. **Completed** jobs open for review after the remaining notes arrive. **Continue** resumes a paused or recoverable interrupted job with its original service, even if the recording moved or you picked another model for new versions. A partial transfer, expired job or unrecoverable failure needs a new version and fresh approval to upload again.

**Stop** requests cancellation from a service that supports it. AMP keeps progress while confirmation is pending. If the provider refuses, the job may still run. Losing the connection never confirms Stop. Discarding a draft or version only removes the local record. Ask the provider to stop first when available.

The companion `amp-model-template` repository includes `examples/hosted.json` and the HTTPS contract in `PROVIDER.md`. Use the [verification guide](VERIFICATION.md#published-catalogs-and-hosted-jobs) to test a loopback simulation without contacting an external transcription service.

### Troubleshooting

| Symptom | What to check |
| --- | --- |
| Models shows a saved catalog | Reopen **Transcription** when connected, or select **Models → Refresh now** to retry immediately. In **Manual only** mode, use **Refresh now**. Installed models and completed versions remain available. |
| **Download & Transcribe** appears | AMP needs the selected revision. Select an installed model for offline work. A local API still needs its program running. |
| Missing or incompatible transcription worker | Open **Models → Refresh now**, then download the model to install the worker for your platform. If AMP cannot verify the signature, check for an AMP update or contact the publisher. |
| Original audio unavailable | Choose **Locate File** and point to the same recording. A different file starts a separate draft. Completed versions can still play as MIDI. |
| Preview waits at the dashed line | If the button shows **Pause**, playback will continue when more MIDI is ready. Choose **Song** on the mix slider to listen ahead. A final-only model provides MIDI at the end. |
| Game stutters while transcribing on the GPU | Try **Pause and unload if supported**. Throttle inserts waits between batches, so a single batch can still use the GPU heavily. Choose CPU and cap threads if you want to reserve the GPU. |
| No GPU appears | Check the selected model, installed drivers and worker backend. CPU-only builds list CPU. Windows and Linux release workers support Vulkan. Compatible macOS builds use Metal. |
| Paused after returning to AMP | A song or a held live note still takes priority over window focus. End playback and release keys to start the timer. Resume a manual or interrupted version with **Continue**. |
| A provider is unavailable | Start the local service or verify the published endpoint. Retry in **Models**. Use **Check status** for an interrupted hosted upload before requesting a new version. |

## Standalone WAV conversion

Run `amp-convert --help` in this kit. Keep the `amp-muscriptor` worker next to the CLI. Neither executable downloads weights, sends audio to a service or simulates game input.

Use audio that you own or have permission to transcribe. The optional MuScriptor Small, Medium and Large weights are CC BY-NC 4.0. Read the bundled third-party notices before downloading or using them. They are separate from the application and from the MIT-licensed inference engine.

For the standalone MuScriptor CLI, place a copy of the verified `manifest.json` beside the chosen GGUF file and pass its path with `--catalog`. Use a separate directory to keep the desktop catalog intact. A local build of the official add-on generates a manifest with `npm ci --ignore-scripts` followed by `npm run build`. See its `dist/manifest.json` for pinned download URLs, sizes and SHA-256 hashes.

```sh
amp-convert --catalog Models/MuScriptor/manifest.json input.wav output.mid
amp-convert --instrument acoustic_piano --threads 4 input.wav piano.mid
amp-muscriptor --instruments
amp-muscriptor --devices
```

The standalone CLI supports RIFF WAV with 8/16/24/32-bit integer PCM or 32-bit floating point. The source stays untouched. AMP measures the original channel peaks every 10 ms and feeds a separate downmixed, filtered 16 kHz mono stream to the model. The model requires one full inference buffer of approximately 230 MB per hour. The desktop preview reader preserves the original channel count and sample rate with a bounded queue of short blocks.

The standalone MuScriptor CLI defaults to Medium. Omit instrument filters for automatic detection. Repeat `--instrument` to request multiple groups. The classifier can make mistakes. Use `--json` for timed notes in source microseconds. Ctrl+C cancels conversion. An empty result creates no MIDI file. Specify a new output name each time.

The exported Type 1 file uses a separate tempo track at 120 BPM, 1,000 ticks per quarter note, a named track per part and channel 10 for drums. These are encoding choices. MuScriptor does not estimate velocity, so fallback velocity is 100. More than 15 simultaneous melodic sounds need explicit `--allow-channel-reuse` to share instrument sounds.

## Build from the AMP repository

### Desktop models

The two default add-ons, [amp-model-muscriptor](https://github.com/Jed556/amp-model-muscriptor) and [amp-model-dettato](https://github.com/Jed556/amp-model-dettato), each own a native build and release workflow. In each repository, run `npm ci --ignore-scripts`, `npm run build` and `npm run build:workers`. Each produces `dist/manifest.json` and one host ZIP under `dist/workers/`. Return to Auto MIDI Player and run `node scripts/stage-model-addons.mjs` to sign and stage the ZIPs with a disposable development key. The script expects both checkouts under `../AutoMidiPlayer-Models/` or a parent folder passed as the first argument. Rebuild the debug app to trust the disposable public key. While a staged manifest is present, debug builds use it in place of GitHub refreshes for that add-on and keep the release catalog cache separate. Remove its JSON file from `target/transcription/local-packages/` to resume live refreshes. Release builds ignore local staging and use the trusted, comma-separated public keys in `AMP_MODEL_PUBLIC_KEYS`. Keep each private key in its add-on’s `AMP_MODEL_SIGNING_KEY` release secret. See the [verification guide](VERIFICATION.md#native-model-packages) to check each installation.

The publisher signs the worker metadata for each platform. Official AMP builds receive only trusted public keys via `AMP_MODEL_PUBLIC_KEYS`. See [the signing guide](https://github.com/Jed556/amp-model-template/blob/main/PROVIDER.md#signing-and-trust) for the archive layout, key format and verification steps.

### Standalone MuScriptor CLI

Use Node 22+, Git, Rust, CMake 3.24+, Ninja and a C++23 toolchain with `std::expected`. Windows uses the Visual Studio C++ desktop tools. On Linux use GCC 14 or later. On macOS use a current Xcode toolchain. The default build is CPU only.

```sh
pnpm build:transcriber
pnpm build:transcriber --offline
```

The first build fetches the three exact Git revisions in [the worker pins](../../scripts/transcriber-package.mjs) and compiles the helper with static inference libraries. Cached source trees are checked for changes before use. The CLI kit lands in `dist/transcriber/<host-triple>/` with license texts and a build record. Use `pnpm build:transcriber --worker-only` to stage the MuScriptor fallback under `src-tauri/binaries/` without building the CLI. Dev mode, the editor and the ordinary unit tests need no engine build.

Local builds reuse the pinned checkouts in `target/transcription/`, including for `--offline`. GitHub Actions uses `dist/transcriber-build/` so Cargo cache cleanup cannot strip files from the source repositories.

Use `--variants` for runtime selection among x86-64-v2, F16C and x86-64-v3. This needs llvm-objcopy, llvm-ar, llvm-nm, llvm-objdump and clang-cl on Windows. With Visual Studio 2026's 14.52 headers, use Clang 22 or newer. To match CI, run `node scripts/stage-windows-llvm.mjs` and prepend `target/transcription/llvm/bin` to the build shell's PATH.

The baseline build also runs on older x86-64 CPUs and can be much slower. Use `--host` for a local benchmark only. Host builds use the build computer's instruction set, live in a separate kit and never stage a release sidecar. Windows workers link their C++ runtime statically. The standalone CLI is built independently.

Use `--gpu` with a Vulkan SDK on Windows/Linux, or Metal on Apple Silicon. Use CPU on Intel Macs. Accelerated kits have a `-vulkan` or `-metal` directory suffix. Use `amp-muscriptor --devices` from the chosen kit to see that build's device indices.

The CLI accepts `--device cpu`, `auto` or an explicit device index. The CPU budget defaults to half the available logical threads rounded down, with a minimum of one. A manual value is capped at the current available count. GPU jobs use this budget for CPU-side work. `--gpu-duty 25` experiments with waiting for three times the preceding chunk's work after flushing its notes. It leaves the final chunk untouched. This is a processing-time target. Initialization and individual kernels may still cause spikes. CPU jobs do not wait for a GPU budget.

### Windows model loading

MSVC and clang-cl builds use [a Windows patch](windows-gguf.patch) to read each tensor in one bulk request. CMake patches a copy of the pinned loader in the build directory and stops if the patch no longer applies. The checkout stays clean. Model verification, upload progress, cancellation and the engine identifier used for saved drafts are unchanged.

After changing the reader, rebuild the staged worker before packaging. For a Windows x64 Vulkan build, run `pnpm build:transcriber --gpu --variants --worker-only`. The [reader regression test](VERIFICATION.md#windows-model-reader) runs against the Windows CPU build without downloading weights.

## Protocol and checks

The standalone MuScriptor CLI checks weight length and SHA-256 before starting its sibling worker. Its arguments are the weights path, thread count, device, duty target, optional `--resume` and optional instrument groups. When resuming, standard input begins with a little-endian unsigned 32-bit length and the matching binary engine state. Every invocation then reads a little-endian unsigned 64-bit sample count and mono little-endian float32 samples.

The host keeps the pipe open until completion. A subsequent byte of zero interrupts decoding at the next cancellation check. The worker sends `paused` after all completed updates and keeps the model and audio until the host releases them. Bytes 1 through 100 resume from the last complete update or adjust duty, with 100 ending a pacing wait. Closing the pipe cancels the worker. `--engine-id` identifies the engine and protocol revision. `--session-features` reports `interruptible-pause` independently of the checkpoint format.

The desktop service stores note changes and their engine resume point together in `converter/checkpoints`. It advances the draft cursor only after writing the update. Recovery verifies the chain, original file digest, model identity, engine and conversion settings. The final assembly has no restart token, so the previous checkpoint remains available until the completed result is saved.

Standard output is newline-delimited JSON for loaded, finalized note, progress and done events. Standard error is reserved for diagnostics. Both a successful exit and a matching final count are required. A chunk can reach 100% before the last notes are flushed. Use the finalized time for preview readiness and wait for the completion message before saving.

The MuScriptor worker groups notes by first-seen instrument, preserving the same slots through completion. Each progress callback commits one batch, including silent batches. The renderer polls a small progress summary. Only a visible review requests the active draft and version’s notes after its last revision. A cursor of zero requests a snapshot. The stored result replaces the live score at completion. The preview shares the player's SoundFonts, runs its own voices on a common audio clock and queues three 10 ms stereo blocks. The MIDI waveform uses eight-second tiles and discards distant tiles as the viewport moves.

```sh
cargo test -p amp-core --locked --test transcription --test transcription_catalog --test transcription_offline
cargo run --release --locked -p amp-core --example transcription_probe -- sample.wav
cargo run --release --locked -p amp-core --example transcription_probe -- channels.wav --drums
```

The probe renders repeated isolated piano attacks using the bundled GeneralUser GS soundfont. It creates a new file only. Use the resulting WAV for a local smoke test. The source recording, model weights, CPU/GPU caches and MIDI outputs stay outside version control.

For the opt-in tests, set `AMP_TRANSCRIBER_KIT` to the kit directory, `AMP_TRANSCRIBER_CATALOG` to the installed Default manifest and `AMP_TRANSCRIBER_PROBE` to `sample.wav`. Set `AMP_TRANSCRIBER_DRUM_PROBE` to `channels.wav` to check mixed instrumentation and drum routing. Run from the repository root.

```sh
cargo test --release --locked -p amp-core --test transcription_offline -- --include-ignored --test-threads=1
cargo test --release --locked -p amp-core --lib cancel_paused_worker_after_load -- --ignored
cargo test --release --locked -p amp-core --lib resume_with_a_new_worker -- --ignored
cargo test --release --locked -p amp-core --test transcription_timing -- --ignored --nocapture
# With AMP_TRANSCRIBER_KIT set to an accelerated build
cargo test --release --locked -p amp-core --lib changing_gpu_duty_interrupts_the_wait -- --ignored --nocapture
```

The timing test runs two pairs in reverse order. It compares Auto with a raw engine thread count of zero, measures delay until each AMP preview block is ready and counts missed one-block deadlines. It runs without a physical audio device, keyboard simulation or game input. Test actual device underruns and game frame times separately.
