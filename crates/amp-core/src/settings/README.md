# Settings file layout

`settings.json` follows the Settings menu. AMP reads older flat files automatically and groups the preferences on startup. If both layouts contain the same preference, the grouped value wins. Back up your profile before switching back to an older build, which can write the flat layout again.

| Settings section | JSON key | Examples |
| --- | --- | --- |
| Player | `player` | Key delay, overlap behavior, auto-correction |
| Audio | `audio` | Synth mode, SoundFonts, volume and normalization |
| MIDI input | `input` | MIDI port and `pedalsEnabled` |
| MIDI Transcription | `midiTranscription` | Processing device, CPU limit, GPU pacing, game protection and idle delay |
| Hotkeys | `shortcuts` | `enabled`, `bindings` and `mouseStopClick` |
| New Song Defaults | `songDefaults` | Speed, transpose, note merging and song details |
| MIDI Sources | `midiSources` | Ordered list of sources and their enabled status |
| Style | `ui` | Theme, language, animation, scrolling and accent colors |
| System | `system` | Minimize and close to tray |
| Updates | `updates` | Check frequency, automatic downloads and beta releases |
| Locations | `locations` | Game paths, MIDI folder and scanning |
| Storage | `storage` | Cache limits and cleanup |
| Crash Reporting | `crashReporting` | Telemetry consent |
| Alerts | `alerts` | Permission reminders |
| Debug | `debug` | Debug mode and logging |

`settings.json` stores `accentColor`, `customAccentColor` and `useCustomAccentColor` under `ui`. The `ui` section in `state.json` holds scroll positions, the selected playlist, song sorting, Studio layout and playback progress.

The conversion controls in Alerts share `midiTranscription.whenModelCanPause` and `midiTranscription.whenModelCannotPause` with MIDI Transcription. AMP stores no duplicate choices under `alerts`. The defaults are `pauseConversion` and `alwaysAsk`, respectively. Turning off `playbackProtection` preserves both choices and `resumeDelaySeconds` (300 by default).

`midiTranscription.preloadModels` defaults to `true`. Opening audio or returning to an unfinished draft can load the local model before Transcribe or Continue. The unused preload expires after one minute or on leaving Transcription. This switch is independent of `modelRetention`, which controls how long a model stays loaded after a job finishes or pauses. AMP stores no preload status in `state.json`.

## Game selections

AMP stores `activeGameId`, `selectedInstrumentIds` and `selectedLayoutIds` under `game` in `state.json`. Each field appears only when saved. AMP moves older root-level selections into `game` on startup. If a field appears in both places, the value under `game` wins. Resetting preferences preserves these selections.
