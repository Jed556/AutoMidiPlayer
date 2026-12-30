# Renderer components

Views compose controls and supply the state for each screen. Import components directly from the folder that owns them.

## Reusing the roll and sidebar

[StudioView](../views/StudioView.svelte) and [ConverterView](../views/ConverterView.svelte) show the same surfaces with different content.

- [PianoRoll](PianoRoll/PianoRoll.svelte) keeps the canvas, timeline, and playhead in sync. Pass a [source](PianoRoll/rollSource.ts), the visible tracks, and the view's active state. Bind zoom and playhead lock when the view needs to remember them.
- Use the `header`, `waveform`, `footer`, and `empty` snippets for view-specific content. The waveform receives the roll's horizontal scroll, zoom, and playhead position.
- The [Studio source](Studio/studioSource.ts) handles marker edits, auditioning, and fit requests for a song. Transcribe supplies a preview transport that can receive notes during playback.
- [RightSidebar](Sidebar/RightSidebar.svelte) provides the collapse control and renders its children. The view supplies the label, collapsed state, and toggle handler. [SidebarPanels](Sidebar/SidebarPanels.svelte) handles switching between panels.

## Where to put changes

Keep controls such as buttons, sliders, and dropdowns in `Common`. Use `Text`, `Feedback`, `Icons`, and `Layout` for shared presentation. Feature folders such as `Library`, `Tracks`, `Playback`, and `Instrument` own their components and local helpers.

Keep calculations used across views in [utils](../utils). Put renderer tests in [tests](../../../../tests) as `*.test.mjs`. Native unit tests use sibling `*_tests.rs` files, with test-only declarations in the owning Rust module.
