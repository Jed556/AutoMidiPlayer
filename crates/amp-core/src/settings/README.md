# Settings file layout

`settings.json` follows the Settings menu. AMP reads older flat files automatically and groups the preferences on startup. If both layouts contain the same preference, the grouped value wins. Back up your profile before switching back to an older build, which can write the flat layout again.

| Settings section | JSON key | Examples |
| --- | --- | --- |
| Player | `player` | Key delay, overlap behavior, auto-correction |
| Audio | `audio` | Synth mode, SoundFonts, volume and normalization |
| MIDI input | `input` | MIDI port and `pedalsEnabled` |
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
