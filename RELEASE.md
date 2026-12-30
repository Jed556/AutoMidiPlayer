<!-- release-prepared: v8.45.7-beta -->

### ✨ What's New

- Manage macOS permissions for game detection and playback ([a0447ed](https://github.com/Jed556/AutoMidiPlayer/commit/a0447ed81c10474a9f711901f20f68ee80716690))
- Add audio-to-MIDI transcription with model management and track review ([50440ba](https://github.com/Jed556/AutoMidiPlayer/commit/50440ba7efc51dc5e2a07ed9ab233aac0479c783))
- Refine transcription settings and animate track controls ([7a4cf5c](https://github.com/Jed556/AutoMidiPlayer/commit/7a4cf5ce500b856426b52f9edcaf85ec6e39d8b8))
- Improve transcription previews, model controls and progress tracking ([8ed3e9a](https://github.com/Jed556/AutoMidiPlayer/commit/8ed3e9a7cccf8bcb523531655090a3af34dbbb01))
- Refine shared controls, settings search and in-app shortcuts ([3ed40ca](https://github.com/Jed556/AutoMidiPlayer/commit/3ed40ca7aca196697f2d56b4db22b1af5cc56627))

### 🛠️ Changes

- Group saved preferences by Settings section ([63195ce](https://github.com/Jed556/AutoMidiPlayer/commit/63195ce8ac2b50b610f6f4af1b81112fd131e80b))
- Share piano roll and sidebar components across views ([2da53ea](https://github.com/Jed556/AutoMidiPlayer/commit/2da53ea715c463d78ff243d32106574203264aa0))
- Migrate deprecated Svelte classes, actions and template constants ([f914ac2](https://github.com/Jed556/AutoMidiPlayer/commit/f914ac2294dcbb533a8ce3a87010f2d8775a908a))

### 🐛 Bug Fixes

- Show brief piano roll strikes and highlight active Transcribe tracks ([ac7263c](https://github.com/Jed556/AutoMidiPlayer/commit/ac7263c02d62152403d5d106f2026b1ac3987862))
- Restore Instrument chord and fret previews ([6f1f81b](https://github.com/Jed556/AutoMidiPlayer/commit/6f1f81b351ee5c4cf05c72f306e64f91284f49e4))
- Interrupt transcription on pause and retain the loaded model ([b131d2b](https://github.com/Jed556/AutoMidiPlayer/commit/b131d2b91c0c7c8c695bd8e5aff4c89d7b160134))
- Reduce release log noise and record transcription milestones ([8ab1b7d](https://github.com/Jed556/AutoMidiPlayer/commit/8ab1b7d4b3462eeaace5d21cbeae46a0ffe9f0b3))
- Build the Windows transcription worker with Clang 22 ([57d8f28](https://github.com/Jed556/AutoMidiPlayer/commit/57d8f28887be62613f5fa01a1db57a4106e9cc96))

---

### 📥 Downloads & Installation

| Platform | Package | Notes |
| :--- | :--- | :--- |
| **Windows x64** | [`AutoMidiPlayer_v8.45.7-beta_windows-x64-setup.exe`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_windows-x64-setup.exe) | Standard silent-updating installer |
| **Windows x64** | [`AutoMidiPlayer_v8.45.7-beta_windows-x64-portable.zip`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_windows-x64-portable.zip) | Extract and run `Auto MIDI Player.exe` (no install required, supports in-app updates) |
| **macOS (Apple Silicon)** | [`AutoMidiPlayer_v8.45.7-beta_macos-arm64.dmg`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_macos-arm64.dmg) | Drag to `/Applications` (first launch needs **Open Anyway**, see [macOS launch notes](https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started#macos-first-launch)) |
| **macOS (Intel)** | [`AutoMidiPlayer_v8.45.7-beta_macos-x64.dmg`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_macos-x64.dmg) | Drag to `/Applications` (first launch needs **Open Anyway**, see [macOS launch notes](https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started#macos-first-launch)) |
| **Linux (AppImage)** | [`AutoMidiPlayer_v8.45.7-beta_linux-x64.AppImage`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_linux-x64.AppImage) | Standalone AppImage |
| **Linux (Debian / Ubuntu)** | [`AutoMidiPlayer_v8.45.7-beta_linux-x64.deb`](https://github.com/Jed556/AutoMidiPlayer/releases/download/v8.45.7-beta/AutoMidiPlayer_v8.45.7-beta_linux-x64.deb) | Debian package |

> [!NOTE]
> macOS and Linux support should work in theory, however it isn't tested due to my system's limitations, so help in testing would be appreciated!

---

### 📖 Documentation & Wiki

- Check out the [Wiki & Getting Started Guide](https://github.com/Jed556/AutoMidiPlayer/wiki) for detailed setup and usage tutorials.
- Found a bug or have a suggestion? Open an issue on our [GitHub Issues](https://github.com/Jed556/AutoMidiPlayer/issues) page!

**Full Changelog**: [v8.40.0-beta...v8.45.7-beta](https://github.com/Jed556/AutoMidiPlayer/compare/v8.40.0-beta...v8.45.7-beta)
