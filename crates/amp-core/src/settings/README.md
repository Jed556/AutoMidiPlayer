# Settings file layout

`settings.json` follows the Settings menu. AMP reads older flat files automatically and groups the preferences on startup. If both layouts contain the same preference, the grouped value wins. Back up your profile before switching back to an older build, which can write the flat layout again.

| Settings section | JSON key | Examples |
| --- | --- | --- |
| Player | `player` | Key delay, overlap behavior, auto-correction |
| Audio | `audio` | Synth mode, SoundFonts, volume and normalization |
| MIDI input | `input` | MIDI port and `pedalsEnabled` |
| Transcription Models | `midiTranscription` | Dropdown order and individual model visibility |
| MIDI Transcription | `midiTranscription` | Model catalog refresh interval, processing device, CPU limit, GPU pacing, game protection and idle delay |
| Hotkeys | `shortcuts` | `inApp` and `global` shortcuts |
| New Song Defaults | `songDefaults` | Speed, transpose, note merging and song details |
| MIDI Sources | `midiSources` | Ordered list of sources and their enabled status |
| Style | `ui` | Theme, language, animation, scrolling and accent colors |
| System | `system` | Minimize and close to tray |
| Updates | `updates` | Check frequency, automatic downloads and beta releases |
| Locations | `locations` | Game paths, MIDI folder and scanning |
| Storage | `storage` | Cache limits and cleanup |
| Crash Reporting | `crashReporting` | Telemetry consent |
| Alerts | `alerts` | Local AI transcription and permission reminders |
| Debug | `debug` | Debug mode and logging |

`shortcuts.inApp` and `shortcuts.global` each store their own `enabled` flag and `bindings` list. In-app shortcuts work while Auto MIDI Player has focus. By default, Space toggles play/pause and the other general in-app playback actions are unassigned. Global shortcuts also work while another app has focus. AMP moves existing shortcuts and `mouseStopClick` into `shortcuts.global` on startup. If both layouts exist, each scoped value takes precedence, including disabled shortcuts and cleared bindings.

`shortcuts.inApp.pianoRoll` stores zoom, seeking, scrolling and marker bindings for the piano roll. `shortcuts.inApp.sheet` stores zoom and fit-to-width bindings for the sheet view. Both lists use the same `shortcuts.inApp.enabled` switch as the general playback shortcuts. AMP supplies defaults for missing lists and preserves explicit empty lists and custom bindings.

`settings.json` stores `accentColor`, `customAccentColor` and `useCustomAccentColor` under `ui`. The `ui` section in `state.json` holds scroll positions, the selected playlist, song sorting, Studio layout and playback progress.

The conversion controls in Alerts share `midiTranscription.whenModelCanPause` and `midiTranscription.whenModelCannotPause` with MIDI Transcription. AMP stores no duplicate choices under `alerts`. Both default to `alwaysAsk`. Turning off `playbackProtection` preserves both choices and `resumeDelaySeconds` (120 by default).

`midiTranscription.catalogRefreshInterval` accepts `everyOpen` (default), `10min`, `hourly`, `daily`, `weekly` or `manual`. When Transcription opens, AMP checks each catalog independently. Only a successful check starts a timed interval. AMP retries failed checks on the next visit unless automatic checks are disabled. **Refresh now** always bypasses the interval. App updates keep their own schedule under `updates.updateCheckFrequency`.

`midiTranscription.modelOrder` and `midiTranscription.hiddenModels` default to empty arrays. Both store full model IDs, so two add-ons can use the same short ID independently. Models without a saved position follow the ordered entries in catalog order. Missing IDs are ignored. Hiding a model keeps its files, source and draft references intact.

`midiTranscription.preloadModels` defaults to `true`. Opening audio or returning to an unfinished draft can load the local model before Transcribe or Continue. The unused preload expires after one minute or on leaving Transcription. This switch is independent of `modelRetention`, which controls how long a model stays loaded after a job finishes or pauses. AMP stores no preload status in `state.json`.

## Game selections

AMP stores `activeGameId`, `selectedInstrumentIds` and `selectedLayoutIds` under `game` in `state.json`. Each field appears only when saved. AMP moves older root-level selections into `game` on startup. If a field appears in both places, the value under `game` wins. Resetting preferences preserves these selections.
