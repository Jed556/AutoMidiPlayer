<div align="center">
  <br>
  <p>
    <a href="https://github.com/Jed556/AutoMidiPlayer"><img src="https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/branding.png" width="500" alt="Auto MIDI Player【AMP】" /></a>
  </p>
  <p>
    <a href="https://github.com/Jed556/AutoMidiPlayer/releases"><img alt="Beta" src="https://img.shields.io/github/v/release/Jed556/AutoMidiPlayer?include_prereleases&color=35566D&label=Beta&logo=data:image/svg+xml;base64,PCFET0NUWVBFIHN2ZyBQVUJMSUMgIi0vL1czQy8vRFREIFNWRyAxLjEvL0VOIiAiaHR0cDovL3d3dy53My5vcmcvR3JhcGhpY3MvU1ZHLzEuMS9EVEQvc3ZnMTEuZHRkIj4KDTwhLS0gVXBsb2FkZWQgdG86IFNWRyBSZXBvLCB3d3cuc3ZncmVwby5jb20sIFRyYW5zZm9ybWVkIGJ5OiBTVkcgUmVwbyBNaXhlciBUb29scyAtLT4KPHN2ZyB3aWR0aD0iODAwcHgiIGhlaWdodD0iODAwcHgiIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0ibm9uZSIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIiBzdHJva2U9IiNmZmZmZmYiPgoNPGcgaWQ9IlNWR1JlcG9fYmdDYXJyaWVyIiBzdHJva2Utd2lkdGg9IjAiLz4KDTxnIGlkPSJTVkdSZXBvX3RyYWNlckNhcnJpZXIiIHN0cm9rZS1saW5lY2FwPSJyb3VuZCIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIvPgoNPGcgaWQ9IlNWR1JlcG9faWNvbkNhcnJpZXIiPiA8cGF0aCBkPSJNNyA4TDMgMTEuNjkyM0w3IDE2TTE3IDhMMjEgMTEuNjkyM0wxNyAxNk0xNCA0TDEwIDIwIiBzdHJva2U9IiNmZmZmZmYiIHN0cm9rZS13aWR0aD0iMiIgc3Ryb2tlLWxpbmVjYXA9InJvdW5kIiBzdHJva2UtbGluZWpvaW49InJvdW5kIi8+IDwvZz4KDTwvc3ZnPg=="></a>
    <a href="https://github.com/Jed556/AutoMidiPlayer/releases/latest"><img alt="Stable" src="https://img.shields.io/github/v/release/Jed556/AutoMidiPlayer?color=35566D&label=Stable&logo=data:image/svg+xml;base64,PCFET0NUWVBFIHN2ZyBQVUJMSUMgIi0vL1czQy8vRFREIFNWRyAxLjEvL0VOIiAiaHR0cDovL3d3dy53My5vcmcvR3JhcGhpY3MvU1ZHLzEuMS9EVEQvc3ZnMTEuZHRkIj4KDTwhLS0gVXBsb2FkZWQgdG86IFNWRyBSZXBvLCB3d3cuc3ZncmVwby5jb20sIFRyYW5zZm9ybWVkIGJ5OiBTVkcgUmVwbyBNaXhlciBUb29scyAtLT4KPHN2ZyB3aWR0aD0iODAwcHgiIGhlaWdodD0iODAwcHgiIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0ibm9uZSIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIiBzdHJva2U9IiNmZmZmZmYiPgoNPGcgaWQ9IlNWR1JlcG9fYmdDYXJyaWVyIiBzdHJva2Utd2lkdGg9IjAiLz4KDTxnIGlkPSJTVkdSZXBvX3RyYWNlckNhcnJpZXIiIHN0cm9rZS1saW5lY2FwPSJyb3VuZCIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIvPgoNPGcgaWQ9IlNWR1JlcG9faWNvbkNhcnJpZXIiPiA8cGF0aCBkPSJNMjAuNSA3LjI3NzgzTDEyIDEyLjAwMDFNMTIgMTIuMDAwMUwzLjQ5OTk3IDcuMjc3ODNNMTIgMTIuMDAwMUwxMiAyMS41MDAxTTE0IDIwLjg4OUwxMi43NzcgMjEuNTY4NEMxMi40OTM0IDIxLjcyNiAxMi4zNTE2IDIxLjgwNDcgMTIuMjAxNSAyMS44MzU2QzEyLjA2ODUgMjEuODYzIDExLjkzMTUgMjEuODYzIDExLjc5ODYgMjEuODM1NkMxMS42NDg0IDIxLjgwNDcgMTEuNTA2NiAyMS43MjYgMTEuMjIzIDIxLjU2ODRMMy44MjI5NyAxNy40NTczQzMuNTIzNDYgMTcuMjkwOSAzLjM3MzY4IDE3LjIwNzcgMy4yNjQ2MyAxNy4wODkzQzMuMTY4MTYgMTYuOTg0NyAzLjA5NTE1IDE2Ljg2MDYgMy4wNTA0OCAxNi43MjU0QzMgMTYuNTcyNiAzIDE2LjQwMTMgMyAxNi4wNTg2VjcuOTQxNTNDMyA3LjU5ODg5IDMgNy40Mjc1NyAzLjA1MDQ4IDcuMjc0NzdDMy4wOTUxNSA3LjEzOTU5IDMuMTY4MTYgNy4wMTU1MSAzLjI2NDYzIDYuOTEwODJDMy4zNzM2OCA2Ljc5MjQ4IDMuNTIzNDUgNi43MDkyOCAzLjgyMjk3IDYuNTQyODhMMTEuMjIzIDIuNDMxNzdDMTEuNTA2NiAyLjI3NDIxIDExLjY0ODQgMi4xOTU0MyAxMS43OTg2IDIuMTY0NTRDMTEuOTMxNSAyLjEzNzIxIDEyLjA2ODUgMi4xMzcyMSAxMi4yMDE1IDIuMTY0NTRDMTIuMzUxNiAyLjE5NTQzIDEyLjQ5MzQgMi4yNzQyMSAxMi43NzcgMi40MzE3N0wyMC4xNzcgNi41NDI4OEMyMC40NzY2IDYuNzA5MjggMjAuNjI2MyA2Ljc5MjQ4IDIwLjczNTQgNi45MTA4MkMyMC44MzE4IDcuMDE1NTEgMjAuOTA0OSA3LjEzOTU5IDIwLjk0OTUgNy4yNzQ3N0MyMSA3LjQyNzU3IDIxIDcuNTk4ODkgMjEgNy45NDE1M0wyMSAxMi41MDAxTTcuNSA0LjUwMDA4TDE2LjUgOS41MDAwOE0xNiAxOC4wMDAxTDE4IDIwLjAwMDFMMjIgMTYuMDAwMSIgc3Ryb2tlPSIjZmZmZmZmIiBzdHJva2Utd2lkdGg9IjIiIHN0cm9rZS1saW5lY2FwPSJyb3VuZCIgc3Ryb2tlLWxpbmVqb2luPSJyb3VuZCIvPiA8L2c+Cg08L3N2Zz4="></a>
    <a href="https://github.com/Jed556/AutoMidiPlayer/releases/latest"><img alt="Downloads" src="https://img.shields.io/github/downloads/Jed556/AutoMidiPlayer/total?label=Downloads&logo=data:image/svg+xml;base64,PCFET0NUWVBFIHN2ZyBQVUJMSUMgIi0vL1czQy8vRFREIFNWRyAxLjEvL0VOIiAiaHR0cDovL3d3dy53My5vcmcvR3JhcGhpY3MvU1ZHLzEuMS9EVEQvc3ZnMTEuZHRkIj4KDTwhLS0gVXBsb2FkZWQgdG86IFNWRyBSZXBvLCB3d3cuc3ZncmVwby5jb20sIFRyYW5zZm9ybWVkIGJ5OiBTVkcgUmVwbyBNaXhlciBUb29scyAtLT4KPHN2ZyB3aWR0aD0iODAwcHgiIGhlaWdodD0iODAwcHgiIHZpZXdCb3g9IjAgMCAyNCAyNCIgZmlsbD0ibm9uZSIgeG1sbnM9Imh0dHA6Ly93d3cudzMub3JnLzIwMDAvc3ZnIj4KDTxnIGlkPSJTVkdSZXBvX2JnQ2FycmllciIgc3Ryb2tlLXdpZHRoPSIwIi8+Cg08ZyBpZD0iU1ZHUmVwb190cmFjZXJDYXJyaWVyIiBzdHJva2UtbGluZWNhcD0icm91bmQiIHN0cm9rZS1saW5lam9pbj0icm91bmQiLz4KDTxnIGlkPSJTVkdSZXBvX2ljb25DYXJyaWVyIj4gPHBhdGggZD0iTTExIDMuMDEyNTRDMTAuOTk4MyAyLjQ2MDI2IDExLjQ0NDYgMi4wMTExNCAxMS45OTY5IDIuMDA5NDFDMTIuNTQ5MiAyLjAwNzY4IDEyLjk5ODMgMi40NTM5OSAxMyAzLjAwNjI3TDExIDMuMDEyNTRaIiBmaWxsPSIjZmZmZmZmIi8+IDxwYXRoIGQ9Ik0xNC4zMTU4IDEwLjI5NTFMMTMuMDI2OSAxMS41OTJMMTMgMy4wMDYyN0wxMSAzLjAxMjU0TDExLjAyNjkgMTEuNTk4M0w5LjczMDAzIDEwLjMwOTVDOS4zMzgyOCA5LjkyMDE4IDguNzA1MSA5LjkyMjE0IDguMzE1OCAxMC4zMTM5QzcuOTI2NSAxMC43MDU2IDcuOTI4NDkgMTEuMzM4OCA4LjMyMDI0IDExLjcyODFMOC4zMjI3NSAxMS43MzA2TDguMzIzNzQgMTEuNzMxNkwxMi4wMzkgMTUuNDIzNkwxNS43MjA2IDExLjcxODdMMTUuNzI2MiAxMS43MTMxTDE1LjcyNyAxMS43MTIzTDE1LjcyNzggMTEuNzExNUwxNS43MzM3IDExLjcwNTZMMTUuNzM0NCAxMS43MDQ5TDE0LjMxNTggMTAuMjk1MVoiIGZpbGw9IiNmZmZmZmYiLz4gPHBhdGggZD0iTTE1LjczNDQgMTEuNzA0OUMxNi4xMjM3IDExLjMxMzEgMTYuMTIxNyAxMC42Nzk5IDE1LjczIDEwLjI5MDZDMTUuMzM4MiA5LjkwMTM0IDE0LjcwNSA5LjkwMzM1IDE0LjMxNTggMTAuMjk1MUwxNS43MzQ0IDExLjcwNDlaIiBmaWxsPSIjZmZmZmZmIi8+IDxwYXRoIGQ9Ik00IDEyQzQgMTAuODk1NCA0Ljg5NTQzIDEwIDYgMTBDNi41NTIyOCAxMCA3IDkuNTUyMjggNyA5QzcgOC40NDc3MSA2LjU1MjI4IDggNiA4QzMuNzkwODYgOCAyIDkuNzkwODYgMiAxMlYxOEMyIDIwLjIwOTEgMy43OTA4NiAyMiA2IDIySDE3QzE5Ljc2MTQgMjIgMjIgMTkuNzYxNCAyMiAxN1YxMkMyMiA5Ljc5MDg2IDIwLjIwOTEgOCAxOCA4QzE3LjQ0NzcgOCAxNyA4LjQ0NzcxIDE3IDlDMTcgOS41NTIyOCAxNy40NDc3IDEwIDE4IDEwQzE5LjEwNDYgMTAgMjAgMTAuODk1NCAyMCAxMlYxN0MyMCAxOC42NTY5IDE4LjY1NjkgMjAgMTcgMjBINkM0Ljg5NTQzIDIwIDQgMTkuMTA0NiA0IDE4VjEyWiIgZmlsbD0iI2ZmZmZmZiIvPiA8L2c+Cg08L3N2Zz4="></a>
  </p>
  <p>
    <a href="https://github.com/zzstar101/awesome-nte"><img align="top" height="26" alt="Listed in Awesome NTE" src="https://raw.githubusercontent.com/zzstar101/awesome-nte/main/assets/badge-listed.svg"></a>
  </p>
</div>

<div align="center">
  <p>A feature-rich MIDI and Guitar Pro player for in-game instruments, built with Svelte 5, Tauri v2, and Rust.</p>
  <i>If you liked this project, consider <a href="CONTRIBUTING.md">contributing</a> or giving a 🌟 star. Thank you~</i>
</div>
<br/>

---


### Supported Games and Instruments

| Game | Bundled instruments |
| --- | --- |
| **Genshin Impact** | 11 instrument entries, including lyres, zithers, pianos, percussion, Nightwind Horn, plus Ukulele and Lingering Euphonia with Keyboard and pad-only Chords modes |
| **Wuthering Waves** | 21-key instrument layout |
| **Neverness to Everness (NTE)** | Piano (21-key and 36-key), Guitar (Keyboard, Chords, Frets, and Mixed modes) |
| **Where Winds Meet** | Guqin |
| **Blue Protocol: Star Resonance** | Piano (61-key and 88-key) |
| **Sky: Children of the Light** | String, keyboard, wind, and percussion instruments |
| **Roblox** | Piano (61-key and 88-key) |
| **Heartopia** | Piano variations, plus string, wind, and percussion instruments in two-row and three-row layouts |
| **Core Keeper** | Pocket Piano, Drumkit, Cello, Harp, Flute, and Ocarina |
| **Harry Potter: Magic Awakened (HPMA)** | Piano (14-key and 36-key) |
| **Petit Planet** | Melody Recorder, Melody Mini Guitar, Melody Maracas, and Melody Mini Snare Drum |

See the [Support wiki page][wiki-support] for details on supported games, instruments, and keyboard layouts.

## Quick Start

1. Launch the desktop app and finish setup. If an old AMP profile is found, you can choose to import it.
2. Choose your game, instrument, input mode (such as **Keyboard**, **Chords**, **Frets**, or **Mixed** where supported), and layout. Make sure they match what you have open in the game.
3. Add your **MIDI** (`.mid`, `.midi`) or **Guitar Pro** (`.gp`, `.gpx`, `.gp5`, `.gp4`, `.gp3`) files with the **+** button in Songs, drop them into AMP, or set a MIDI folder in Settings. You can also find songs in **Discover** or [turn a recording into MIDI](#transcribe-audio-to-midi).
4. Open **Tracks** and keep the parts you want to play. A melody track is a good place to start!
5. Turn on **Listen Mode** to hear the song through your speakers first. Adjust the key, transpose, speed, and note settings as needed.
6. To play in-game, open the game's instrument, turn Listen Mode off, and press **Play**. AMP tries to focus the selected game on Windows, macOS, and X11; losing game focus pauses playback.

When automatic checks are enabled in **Settings → Updates**, AMP checks for new releases in the background at launch. You can use AMP while it checks. If a new version is available, click the download arrow in the upper-right corner to review it.

On **Wayland**, game output requires permission through the desktop's Remote Desktop portal, independently of physical MIDI input. After allowing keyboard access, switch to the game within 30 seconds; song playback waits until AMP loses focus. It sends keys to the focused app and cannot identify the game. Global hotkeys use the desktop's Global Shortcuts portal and show the desktop-approved bindings in Settings. Desktops without either portal report the unavailable feature. See [Getting Started][wiki-getting-started] for platform permissions and troubleshooting.

On **macOS**, the app isn't notarized, so the first launch is blocked by Gatekeeper. Open it once, then click **Open Anyway** in **System Settings → Privacy & Security** (or run `xattr -cr "/Applications/Auto MIDI Player.app"`). If game keys stop working after an update, re-enable AMP under **Privacy & Security → Accessibility**. See [First launch on macOS][wiki-macos-first-launch].

**Accessibility** lets AMP send keystrokes to your game. AMP checks access at startup and when you return to the app. Without access, Listen Mode stays on and its button is disabled. Choose **Open System Settings** and turn on **Auto MIDI Player** under **Privacy & Security → Accessibility**. If it isn’t listed, click **+** to add it. Return to AMP and turn off Listen Mode when you're ready to play in-game.

**Screen Recording is optional.** Once Accessibility is enabled, AMP offers this permission for running games that specify window titles (`windowNames`), including Roblox. Choose **Request Access** to match both the process and window title, or **Use process name** to continue without title matching. Press **Play** again when you're ready. Without access, AMP may confuse games that share a launcher. Game detection reads window metadata without capturing screen images.

Under **Settings → Alerts**, you can control the initial **Accessibility permission** reminder separately from **Accessibility permission lost**, which appears if AMP loses access you previously granted. **Screen Recording permission** controls both reminders for window titles. Checking **Never show this again** turns off the corresponding switch. Manage access in **System Settings → Privacy & Security** under **Accessibility** or **Screen & System Audio Recording**.

AMP uses the active macOS keyboard layout for game keys. If AMP reports a missing key, choose a macOS input source that matches the layout selected in AMP. Both default Roblox piano layouts use QWERTY.

> [!NOTE]
> macOS and Linux support should work in theory, however it isn't tested due to my system's limitations, so help in testing would be appreciated!

## Features

### Make a Song Fit Your Instrument

* **Per-song tuning** - Save key offsets, transpose, speed, BPM, and note settings for the selected instrument, the whole game, or all games. Instrument settings take priority, so the same song can suit different instruments without setting everything up again.
* **Smart transpose and Auto Correct** - Help notes fit instruments with limited ranges or missing sharps and flats. You can also choose Up, Down, or Ignore transposition.
* **Hold Notes and Tap Threshold** - Choose between short key taps and held notes, or tap short notes while holding longer ones.
* **Merge Notes** - Join repeated notes of the same pitch when they overlap or fall within your chosen gap. Try it on songs where repeated taps sound too busy.
* **Guitar Pro & MIDI support** - Import and scan both standard MIDI (`.mid`, `.midi`) and Guitar Pro tabs (`.gp`, `.gpx`, `.gp5`, `.gp4`, `.gp3`). Guitar Pro files expand repeats, alternate endings, and Da Capo / Dal Segno / Coda jumps, and supply written chord marks and brush/strum directions to the guitar arranger.
* **Chord pads** - Switch from **Keyboard** to **Chords** on Genshin Impact's Ukulele or Lingering Euphonia, or on Petit Planet's Melody Mini Guitar.
* **Guitar modes** - NTE's Guitar supports **Keyboard**, **Chords**, **Frets**, and **Mixed** modes.
* **Default configuration updates** - Add missing bundled layouts and instruments on launch. A setup screen reviews changed JSON and duplicate IDs before the player initializes, with opt-in replacement and backed-up removal of older duplicates. See [custom configurations][wiki-config].
* **Pedals and layouts** - Use sustain, sostenuto, and soft pedals where supported. Edit pedal bindings for the selected keyboard layout, and choose from QWERTY, QWERTZ, AZERTY, Dvorak, and other available mappings.

Every game's instrument behaves a little differently. Preview your changes, then try a short section in-game to find what sounds best.

For setup, page and mode synchronization, and limitations, see the [Guitar Modes][wiki-guitar], [Chord Pads Mode][wiki-chords], and [custom configurations][wiki-config] guides on the wiki.

![Changing the key and tempo in Studio, then playing chords on the selected instrument](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/song-settings.gif)

### Listen Before You Play

Listen Mode plays through your speakers using SoundFonts instead of sending game keys. Pick **Game Preview (Adapted)** to hear notes fitted to the selected instrument, or **Full Chromatic (Raw)** to hear the original MIDI pitches.

* **Play In-Game Durations** makes the adapted preview follow Hold Notes, Tap Threshold, and Key Press Delay. Leave it off to keep the MIDI's note lengths.
* Use the bundled **GeneralUser GS** and **Roland GM** SoundFonts, or add your own `.sf2` files.
* Turn on **Automatic gap filling** and arrange SoundFonts in priority order. Missing instruments and notes fall back to the next font in the list.
* Custom SoundFonts stay at their original locations. Removing one from AMP removes its registration and leaves your file alone.
* **Volume Normalization** balances the combined SoundFont audio, including overlapping notes, so quiet and loud passages are easier to listen to.

![Choosing a SoundFont playback mode, adjusting the volume, and previewing a song in Listen Mode](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/listen-mode.gif)

### Play Your Own MIDI Keyboard

Choose a device from **MIDI Input** on the Instrument page. AMP connects automatically so you can start playing right away. It remembers the device and tries to reconnect at launch when it’s available. After unplugging and reconnecting it, use **Refresh** to reconnect.

Live input works with Listen Mode or game output, including note velocity and supported pedals. You can play along with a MIDI song, and the connection stays active while you browse other pages or minimize to the tray. Select **None** to disconnect. See the [MIDI input guide][wiki-how-to-use] for details and platform permissions.

![Connecting a MIDI keyboard and watching notes light up on the game layout and piano keys](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/midi-input.gif)

### Tracks, Studio, and Piano Sheet

* **Tracks** - Play several MIDI tracks together, mute parts you don't need, or solo a part to hear it clearly.
* **Studio** - Follow a live piano roll with note highlighting, a keyboard guide, timeline scrubbing, zoom, and playhead tracking. Switching songs resets horizontal zoom to 80 pixels per second and fits the notes from unmuted tracks vertically. Pausing, resuming, and seeking keep your zoom. Adjust tracks and song settings from the side panel. To hide particles and note glow, turn on **Settings → Style & Appearance → Reduce Piano Roll Effects**.
* **Key change markers** - Add mid-song key offsets in Studio or detect key changes from the MIDI, then edit or disable the markers as needed.
* **Piano Sheet** - Turn the selected song into keyboard notation using your current layout. Adjust the delimiter, grouping, and spacing, and check the legend when a symbol is unfamiliar.

![Muting a track, following playback in Studio, and viewing the arrangement in Piano Sheet](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/tracks-studio-sheet.gif)

### Your Library, Playlists, and Queue

* Import MIDI and Guitar Pro files (or drag and drop them in), scan a library folder, and sort by title, artist, duration, or date added.
* **Date Added** uses the file's last modified date when a song first enters your library. Rescanning, reimporting, or editing the song keeps that date.
* **Auto Detect Base Key** checks new songs and updates the main key when you replace a file and scan or import it again. If AMP can't detect a new key, it keeps the saved one. Renaming a file leaves the key alone. Your game and instrument settings stay in place.
* In **Edit Song Metadata**, click the cover to preview a PNG, JPEG, WebP, or GIF. **Save Changes** copies it to the `Album Art` folder and applies it to that song across all games and instruments. Use the trash button and save to clear a cover and recycle the copy when no other song uses it. Removing the image outside AMP hides it until you restore it at the same path.
* **Last edited by** tracks changes to the title, artist, album, and cover. Playback and instrument settings leave it unchanged. **File source** shows the add-on name for a Discover download. A metadata match alone leaves the file source blank.
* Under **Settings → New Song Defaults → Song Details**, both automatic options start enabled. Filename resolution reads `Title - Artist` on import. Discover can fill or improve each field independently, leaving your edits and deliberately cleared covers in place.
* Search your library, playlists, and queue using spaces, hyphens, or underscores interchangeably. Searching for `Moon Light` also finds `Moon-Light` and `Moon_Light`.
* Organize favorites into **Playlists** and **Liked Songs**, or switch to custom order to drag songs into the order you want. AMP remembers your ordering and scroll positions.
* Add songs to the queue, reorder what's coming next, and use shuffle or repeat for longer listening sessions.
* Schedule a play or pause action from the Instrument page. The timer keeps running while you change pages; keep AMP open for it to fire.

![Opening a playlist, choosing Play Next, and seeing the song move up in the queue](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/library-playlists-queue.gif)

### Desktop Conveniences

* **System tray** - Choose whether minimizing or closing hides AMP to the tray. Use the tray menu to play/pause, skip ahead, reopen the window, or exit.
* **Playback shortcuts** - In **Settings → Hotkeys**, configure **In-app** and **Global** shortcuts independently. Space plays or pauses while the app has focus. Global shortcuts also work in the background, subject to desktop permissions.
* **Piano Roll and Sheet shortcuts** - Customize each view under **Settings → Hotkeys → In-app**. Use Ctrl (⌘ on Mac) with **+** or **−** to zoom, or **0** to reset horizontal zoom in the piano roll or fit the sheet to the window. In Studio and Transcription, use Alt with the same keys for vertical zoom and fit. Marker shortcuts apply only in Studio. A lock marks fixed mouse gestures such as **Ctrl + Wheel** for zoom.
* **Search settings** - Search by setting, description, or dropdown choice. Press Enter to jump to the first match, or use the arrow keys to pick a result. Escape clears the search.
* **Make it yours** - Choose light, dark, or system theme, change the accent color, and switch between English and Simplified Chinese.
* **Text wrapping** - As you resize the window, words slide between lines and Settings cards grow or shrink with them. Adjust **Settings → Style & Appearance → Animation Speed** to change the timing. **Off (Instant)** or your system’s reduced motion setting turns this effect off.
* **Migration** - Import an existing legacy library and settings during setup when detected. Old-data cleanup is optional.
* **System and diagnostics** - Expand **Settings → System → System Details** to see your OS, architecture, and live service status. Collapse it for a rotating one-line summary. You can also open logs and adjust diagnostic settings in Settings.

![Customizing a playback shortcut, the accent color, the theme, and system tray behavior](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/desktop.gif)

### Transcribe Audio to MIDI

Have a recording but no MIDI? Drop it into AMP or choose **Transcribe → Open Audio**. Start with **MuScriptor Medium**, [compare MuScriptor sizes][wiki-transcription-requirements] or try **dettato**. Choose **Download & Transcribe** to install the selected model and its transcription engine. After that, you can transcribe offline.

* **Listen as the notes appear** - MuScriptor shows notes while it works. Use the **Song / MIDI** slider to compare the recording with the detected notes. **Pause** and **Continue** work across restarts if you keep the original recording in place.
* **Review a full performance** - dettato returns all tracks together when it finishes. For drum detection, use a recording with an original sample rate of at least 40 kHz.
* **Compare versions** - Try a different model or instrument selection on the same recording. Open **Versions** and click the pencil beside **Transcription 1** or any other take to rename it. Like the piano from one version and the bass from another? **Combine** them into a new version.
* **Keep the parts you want** - Green **Save** icons mark the tracks to include. At the bottom of the Tracks panel, choose **Save** to add the MIDI to Songs or **Export** to save a separate file.

Use recordings you have permission to transcribe. The [Default models][wiki-transcription-models] run on your device. MuScriptor weights have [noncommercial terms](THIRD-PARTY-LICENSES.md#notice-73f622ef0e26a8487a5d), and [dettato by KobiMusic](https://github.com/kobimusic/dettato) uses Apache 2.0. AMP asks before uploading audio to a hosted provider.

[Step through your first transcription](https://jed556.github.io/AutoMidiPlayer/#transcription) or see the [Transcription guide][wiki-transcription] for supported formats, custom models, and settings.

![Opening a recording, watching notes appear, previewing the result, and adding selected tracks to Songs](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/transcription.gif)

### Discover online MIDI

Discover combines songs from your connected MIDI catalogs. Identical files share a card when AMP can verify the same SHA-256 from a cached MIDI, completed download, or published hash. The card opens with the highest-priority source. Use the switch beside Download to flip through sources and update the open **Details** panel. Select an artist, arranger, or uploader to filter, or play a seekable SoundFont preview. Public previews are cached under **Recents**. Previews from sources that use accounts stay in memory.

Each add-on chooses up to two counts for its cards. BitMidi shows plays. nanoMIDI and MuseScore show downloads when available. The guitar icon shows how many tracks contain notes once the source provides a count or AMP reads the MIDI through Details or Preview. Browsing alone does not fetch MIDI files. BPM remains in **Details**.

Select a card to see **Tracks** below **Details**. AMP reads the saved MIDI or cached preview first. If neither is available, it requests a preview when the source allows it. This shows track names, instruments, and note counts without starting playback or adding the song to Recents. Empty tracks are skipped and the original track numbers are kept. If only instrument names are available, they appear under **Instruments**.

* **Manage add-ons in Settings** - AMP enables nanoMIDI and BitMidi by default on first launch and after you reset settings or clear app data. Under **Settings → MIDI Sources**, you can manage official presets or import a custom catalog using its public HTTPS `manifest.json` URL. See [MIDI Sources setup][wiki-midi-sources] and [Discover guide][wiki-discover].
* **Check source health** - Select the heart icon to the left of the plug or the orange **Cloudflare verification required** tag when it appears. Health shows response time, upstream status, and the full response. You can check a disconnected source without enabling it or sending account cookies. When Settings checks connected sources, an HTTP 5xx error appears beside the source tags. The card also reports upstream 5xx errors returned inside a health snapshot.
* **Verify a source** - Automatic Cloudflare checks run in the background. If you need to interact, Discover opens a compact window with the source name and the verification control. The window shows the Ray ID and your IP address when the source provides them. Press **Esc** to cancel or select **Verify in Auto MIDI Player** from Health to try again.
* **Connect a source account** - Use the green plug to disconnect a source or the unplugged icon to reconnect. Sources that offer sign-in have an account icon beside the trash button. You can enter a source-issued app cookie or sign in on the source’s website when supported. The app keeps the session in your operating system’s credential store. Open the account dialog to check its status or remove it.
* **Source priority** - Drag the numbered handles under **Settings → MIDI Sources** or focus a handle and use the up and down arrows. For each field, AMP checks enabled sources from top to bottom until it finds a usable value. Automatic matching uses the public Discover cache and published hashes without fetching extra previews.
* **Downloads and artwork** - Downloads go to your MIDI library folder or the `MIDIs` folder in app data. AMP saves cover copies under `Album Art`.
* **Clear Cache** - Under **Settings → Storage**, clear the WebView cache and move temporary Discover files to the Recycle Bin in one step. Automatic cleanup and the size limit apply only to Discover.
* **Conflict handling & durability** - On a filename conflict, choose **Overwrite**, **Keep both** (adds a number), or **Cancel**. Downloaded songs stay intact across cache cleanup and app data resets and can be re-imported anytime.
* **Build your own add-on** - Start with the [AMP Discovery Source Template][amp-source-template]. See [source account support](CONTRIBUTING.md#source-account-support) to add sign-in.

![Searching MIDI catalogs, checking song details, previewing a track, and adding it to the library](https://raw.githubusercontent.com/Jed556/AutoMidiPlayer/pages/docs/readme/discover.gif)

## About

### What are MIDI and Guitar Pro files?
MIDI files (`.mid`, `.midi`) and Guitar Pro tabs (`.gp`, `.gpx`, `.gp5`, `.gp4`, `.gp3`) store notes, timing, and instrument tracks rather than recorded audio. AMP lets you choose which tracks to play, then turns their notes into game keys, chord pads, guitar wheel actions, or SoundFont audio. For Guitar Pro files, AMP also uses written chord marks and strum directions to improve guitar playback. The selected instrument, mode, layout, and tuning settings decide which notes fit.

### Can this get me banned?
There is no guarantee that a game permits automated input or that using AMP will avoid account restrictions. Check the game's current rules and use it at your own risk. See the [Disclaimer][wiki-disclaimer] for more information.

## Documentation

[Browse interactive walkthroughs](https://jed556.github.io/AutoMidiPlayer/#walkthroughs) or use the wiki for setup, feature details, and troubleshooting.

- [Wiki Home][wiki-home]
- [Disclaimer][wiki-disclaimer]
- [Getting Started][wiki-getting-started]
- [How To Use][wiki-how-to-use]
  - [Transcription (Audio to MIDI)][wiki-transcription] · [Default models][wiki-transcription-models]
  - [Transcription setup and troubleshooting](native/transcriber/README.md)
- [How it Works][wiki-how-it-works]
- [Support (Supported Games, Instruments, and Keyboards)][wiki-support]
- [FAQ General][wiki-faq]

## Build from Source

### Requirements

* [Git](https://git-scm.com)
* [Node.js](https://nodejs.org) (v24+) & [pnpm](https://pnpm.io)
* [Rust](https://www.rust-lang.org) (MSVC toolchain on Windows, native toolchain on Linux/macOS)
* [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/)
* [CMake](https://cmake.org/) 3.24+, Ninja and a C++23 compiler if building the transcription workers or standalone CLI locally

### Build and run

```bash
git clone --branch main https://github.com/Jed556/AutoMidiPlayer.git
cd AutoMidiPlayer

# Install frontend dependencies
pnpm install --frozen-lockfile

# Start Tauri desktop app in dev mode (Vite + Rust)
pnpm dev

# Build native packages for the current platform
pnpm build

# Build the Windows portable executable in target/release
pnpm build:portable
```

`pnpm dev` starts both the frontend and native backend. `pnpm dev:frontend` starts Vite alone for frontend work; the app's library, settings, and playback require Tauri and do not work as a standalone browser app.

Desktop transcription engines install with their models. AMP also bundles a MuScriptor worker for legacy installations and linked GGUF files. For development, build the workers in [amp-model-muscriptor](https://github.com/Jed556/amp-model-muscriptor) and [amp-model-dettato](https://github.com/Jed556/amp-model-dettato), then run `node scripts/stage-model-addons.mjs` here. Run `pnpm build:transcriber` for the standalone MuScriptor CLI. See the [worker build guide](native/transcriber/README.md#build-from-the-amp-repository) for details.

For platform prerequisites, package formats, and custom game or instrument definitions, see [Getting Started][wiki-getting-started]. Windows, macOS, X11, and Wayland have different permission and focus requirements; a successful build does not verify physical MIDI or in-game behavior on every platform.

## Contributing

Please read [CONTRIBUTING.md](CONTRIBUTING.md).  
For adding notes, instruments, games, or keyboard mappings, see [Getting Started][wiki-getting-started].

Use conventional commit messages so the versioning workflow can assign a version to each eligible commit on `main`. It amends the version files into those commits, preserving author and committer dates while changing commit SHAs. See [Commit Messages and Versioning](CONTRIBUTING.md#commit-messages-and-versioning) for bump rules, previews, and how to sync your local branch after the bot runs.

# Special Thanks

This project was originally forked from **[sabihoshi/GenshinLyreMidiPlayer][GenshinLyreMidiPlayer]** [v4.0.5](https://github.com/sabihoshi/GenshinLyreMidiPlayer/releases/tag/v4.0.5) and later detached into its own repository to enable multi-game support and features that do not fit the original Genshin Impact-only design. Huge thanks for the original work! 🔥

Special thanks to **[Lunaferlone](https://github.com/Lunaferlone)** for helping with QA and testing throughout the rewrite development process! 💖

# License

* This project’s source code is licensed under the [GNU General Public License v3.0](LICENSE).
* This project is based on [sabihoshi/GenshinLyreMidiPlayer][GenshinLyreMidiPlayer]. Original attribution and upstream notices are preserved in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
* "**Auto MIDI Player**" and its logo are trademarks of Jed556. Trademark and branding use are governed by [TRADEMARK.md](TRADEMARK.md).
* This project is not affiliated with or endorsed by miHoYo, KURO GAMES, XD, thatgamecompany, Roblox Corporation, Hotta Studio, Pugstorm, Everstone Studio, or any other rights holder. Genshin Impact™, Wuthering Waves™, Heartopia™, Sky: Children of the Light™, Roblox™, Neverness to Everness™, Core Keeper™, Where Winds Meet™, Petit Planet™, and other game titles and properties belong to their respective owners.
* Third-party libraries and other resources used by this project may be distributed under different licenses and are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

## MIDI Source Add-ons & Takedowns (DMCA)

* Only MIDI Source add-ons explicitly marked as **Official** in Auto MIDI Player are made and maintained by Jed556. All other add-ons (including **Custom** sources added by URL and third-party add-ons) are independent services created, hosted, and operated by their respective owners and are not made, hosted, or endorsed by Auto MIDI Player or Jed556.
* Auto MIDI Player does not host or distribute third-party MIDI catalogs. Add-on owners are solely responsible for the catalogs, MIDI files, artwork, and metadata they serve.
* For copyright, DMCA, or content takedown requests, please contact the respective add-on owner (or the upstream catalog host serving the files) directly. For requests specifically regarding an **Official** add-on maintained by Jed556, contact Jed556 through this repository.
* See the [MIDI Source Add-ons & DMCA Disclaimer](https://github.com/Jed556/AutoMidiPlayer/wiki/Disclaimer#addons-dmca) for additional details.

<br/>

> [!IMPORTANT]
> Older releases use the legacy C#/WPF app and have different features and setup steps.

> [!NOTE]
> I don't have knowledge about music theory, if you find any issues with note mappings or transpositions, please open an issue or PR. Thank you! 💖

[latest]: https://github.com/Jed556/AutoMidiPlayer/releases/latest
[releases]: https://github.com/Jed556/AutoMidiPlayer/releases
[GenshinLyreMidiPlayer]: https://github.com/sabihoshi/GenshinLyreMidiPlayer
[wiki-home]: https://github.com/Jed556/AutoMidiPlayer/wiki
[wiki-getting-started]: https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started
[wiki-config]: https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started#addding
[wiki-macos-first-launch]: https://github.com/Jed556/AutoMidiPlayer/wiki/Getting-Started#macos-first-launch
[wiki-how-to-use]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use
[wiki-transcription]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#transcription
[wiki-transcription-models]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#transcription-models
[wiki-transcription-requirements]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#transcription-requirements
[wiki-chords]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#play-chords
[wiki-guitar]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#play-guitar
[wiki-how-it-works]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-it-Works
[wiki-discover]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#discover
[wiki-midi-sources]: https://github.com/Jed556/AutoMidiPlayer/wiki/How-to-Use#settings-midi-sources
[amp-source-template]: https://github.com/Jed556/amp-source-template
[wiki-support]: https://github.com/Jed556/AutoMidiPlayer/wiki/Support
[wiki-faq]: https://github.com/Jed556/AutoMidiPlayer/wiki/FAQ-General
[wiki-disclaimer]: https://github.com/Jed556/AutoMidiPlayer/wiki/Disclaimer
