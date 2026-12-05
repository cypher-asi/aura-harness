---
name: 'Desktop overview: zoomed-out row of desktops'
overview: Add an overview button just left of the `+` in the desktop tab bar. It zooms out to a centered row of cached, downscaled thumbnails of every desktop, with the current one outlined in the accent. Click, keys, swipe and drag switch desktops with the design system's 150 ms motion, and each frame costs only a few quads once the thumbnails are cached.
created_at: 2026-12-04T20:09:10Z
author: a10a4c13986ccb8c4f428cd03e413ad9bf98e0817929b1d4e50e86141fa70750
model: claude/claude-opus-5-5
machine: aura-rus397-a10a
todos:
- id: branch
  content: git_start_task for the desktop overview
  status: pending
- id: atlas
  content: Add Atlas::image and Atlas::rewrite with a test
  status: pending
- id: tab-bar
  content: Add Hit::Overview box left of + (layout, hit, quads, Model.overview) with tests
  status: pending
- id: layout-thumb
  content: Write overview layout.rs and thumb.rs (shrink) with unit tests
  status: pending
- id: state-cache-shot
  content: Write Overview state, thumbnail cache with atlas upload, and offscreen shot of background tabs
  status: pending
- id: compose
  content: Compose the overview scene (backdrop, thumbnails, accent outline glide, labels, + card, bar)
  status: pending
- id: input
  content: Wire keys, wheel, pointer, drag, click, cursor and the bar button into the shell
  status: pending
- id: tests
  content: Shell tests for open/close, thumbnails, highlight, click, keys, swipe, drag, + card, no session asks
  status: pending
- id: bench-docs
  content: Timing bench, docs/desktop-overview.md, design-system line, changelog fragment
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, aura-desktop tests, file-size check, then git_ship
  status: pending
---

# Desktop overview: zoomed-out row of desktops

Add an overview button just left of the `+` in the desktop tab bar. It zooms out to a centered row of cached, downscaled thumbnails of every desktop, with the current one outlined in the accent. Click, keys, swipe and drag switch desktops with the design system's 150 ms motion, and each frame costs only a few quads once the thumbnails are cached.

## Todos

- [ ] git_start_task for the desktop overview
- [ ] Add Atlas::image and Atlas::rewrite with a test
- [ ] Add Hit::Overview box left of + (layout, hit, quads, Model.overview) with tests
- [ ] Write overview layout.rs and thumb.rs (shrink) with unit tests
- [ ] Write Overview state, thumbnail cache with atlas upload, and offscreen shot of background tabs
- [ ] Compose the overview scene (backdrop, thumbnails, accent outline glide, labels, + card, bar)
- [ ] Wire keys, wheel, pointer, drag, click, cursor and the bar button into the shell
- [ ] Shell tests for open/close, thumbnails, highlight, click, keys, swipe, drag, + card, no session asks
- [ ] Timing bench, docs/desktop-overview.md, design-system line, changelog fragment
- [ ] fmt, clippy -D warnings, aura-desktop tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How the window draws today

The desktop app (`crates/surface/aura-desktop`) draws everything as one list of quads per frame (`scene.rs`). Glyphs, shapes and images are read from one shared atlas texel for pixel, never filtered (`quad.wgsl`, `text/atlas.rs`). A "desktop" is a `Tab` (`tab.rs`) that runs its own terminal UI. Only the tab in front is rendered and painted: `Shell::frame` calls `refresh` (`render_front` and `update_bar`) and then `paint_frame` in `shell/refresh.rs`. The tab bar (`tab_bar.rs`, `tab_bar/quads.rs`) lays out AURA, the numbered tabs and `+`, and a single `Layout` serves both painting and hit testing.

Because the atlas is never filtered, a live scene can't simply be scaled down. A thumbnail therefore has to be an RGBA image that sits in the atlas at its final pixel size and is drawn as one `Fill::Image` quad.

## Decisions

- **Layout: one centered row.** Thumbnails sit in a single row, centered vertically in the area below the bar. A narrower `+` card ends the row. A large active desktop below the row would need an image wider than the 1024 px atlas on HiDPI screens, so it is left out. A thumbnail is at most 28% of the window wide and at most 1024 px. When the row doesn't fit at its minimum width (12%), it scrolls to keep the front desktop in view.
- **Selection is the front tab.** Swiping, arrow keys and dragging switch the front desktop right away while the overview stays open, as GNOME does. The tab bar number follows. Enter, Esc, the button again, or a click on the backdrop closes the overview. A click on a thumbnail switches to that desktop and closes. The `+` card closes the overview and calls `Tabs::new_tab` (the folder picker).
- **Motion comes from the design system.** Opening, closing and the highlight gliding between slots all use `aura_ui::design::FoldMotion` (150 ms, cubic ease-out).
  - Opening: the live front scene stays underneath, a backdrop fades in over the grid area, thumbnails fade in, and the accent outline shrinks from the whole grid area to the front slot. That shrinking outline is the zoom cue.
  - Closing runs the same steps in reverse.
- **Backdrop color:** `palette.bg` mixed with `palette.selection`, so it comes from theme tokens and contrasts with the thumbnails' own background.
- **Thumbnails are a cheap area downsample of the scene.** A new function, `shrink`, walks a scene's quads into a small RGBA buffer at thumbnail scale:
  - Solid quads blend with fractional edge coverage.
  - Glyph and shape masks blend as their color times the slot's mean coverage, cached per atlas slot.
  - Image quads are point-sampled.
  - The tab bar is cropped off, so a thumbnail shows only the grid area.
- **Where thumbnails come from:**
  - The front desktop's thumbnail comes from the scene the painter just drew. It is redone when a full paint happened (`Shell::drawn` changed), at most every 100 ms, and right away when the overview opens, the front changes or the size changes.
  - A background desktop is painted offscreen with a second `Painter` and `Chrome` that the overview owns. This happens when it has no thumbnail, when the size changed, or when `tui.redraw_pending()` says it changed. It runs one desktop per frame, only after the open animation has settled, and at most once a second per desktop while the overview stays open. Until then a placeholder card with the desktop's number is shown.
- **Thumbnails are cached in the atlas.** Each thumbnail keeps its CPU pixels and an atlas slot tagged with the atlas generation. Two new methods are added: `Atlas::image` (store RGBA, returns a slot) and `Atlas::rewrite` (overwrite a slot of the same size in place and mark its rows dirty). Updates then reuse the same rows instead of filling the atlas. If the atlas starts over, every thumbnail is stored again and the shell is marked dirty.
- **Overview button glyph:** a 2×2 grid of outlined squares drawn with quads (`tab_bar::quads::outline`). This avoids adding a Carbon icon to `aura-ui`. While the overview is open, the box is filled with `palette.selection`, the same fill as the front tab.
- **Keys while the overview is open:**
  - Left/Up and Right/Down step one desktop (no wrap). Home and End go to the first and last desktop.
  - Digits 1–9 switch to that desktop and close the overview.
  - Esc and Enter close it.
  - Chords still go to the window's shortcuts (`shortcut`, made `pub(super)`).
  - Nothing reaches the hidden desktop.
- **Swipe direction:** the scroll axis that moved more counts. Pushing content left or down (negative delta) goes to the next desktop. One wheel notch is one desktop. Touchpad pixels and drags step one desktop each time they pass a threshold. For drags the threshold is the slot pitch.

## Code changes

**Tab bar**

- `tab_bar.rs` gets:
  - a `Hit::Overview` variant;
  - an `overview` rectangle placed between the last tab and `+` in `Layout::of`;
  - hit testing for it and an arm in the test-only `rect`;
  - a `Model::overview: bool`.
- `fit` becomes `pub(crate)` so the overview can reuse it for labels.
- The module doc gets a new paragraph after the `Layout` one. The opening lines and the `status` doc are left alone, because RUS394's account-slug change edits them.
- `tab_bar/quads.rs` draws the box (hover fill, open fill, grid glyph) and adds `Hit::Overview` to the `controls_quads` arm.

**Shell wiring (a few lines each, kept under the 500-line limit)**

- `shell/mod.rs`: `mod overview;`, an `overview` field, and the end of `frame` returns `self.overview_frame(now)`.
- `shell/keys.rs`: `if !self.overview_key(press) && !self.shortcut(press)` adds no lines (the file is at 497).
- `shell/pointer/mod.rs`: hooks in `pointer_moved` (after the bar branch), `button`, `wheel` and `pointer_left`.
- `shell/pointer/press.rs`: a `Hit::Overview` arm calls `toggle_overview(now)`.
- `shell/pointer/cursor.rs`: a hand over thumbnails, grabbing while dragging.
- `shell/refresh.rs`: sets `overview` in the bar model and adds `ChatInputs::still(colors, now)` for offscreen chats.

**New module `shell/overview/`**

- `mod.rs`: the `Overview` state (phase, highlight glide, hover, press, swipe accumulator, thumbnail cache, its own painter, chrome, empty bar and scene). Also `toggle_overview`, `overview_frame`, and the module docs that record the choices above.
- `layout.rs`: pure row layout and hit testing (`Spot::Desktop(i)` or `Spot::New`).
- `thumb.rs`: the `shrink` downsampler and the glyph density cache.
- `cache.rs`: thumbnails by tab id, staleness, and atlas upload with generation handling.
- `shot.rs`: offscreen render and paint of a background desktop.
- `compose.rs`: builds the overview scene: live scene and backdrop while animating, thumbnails or placeholders, outlines and labels, the `+` card, then the tab bar drawn with `Bar::quads`.
- `input.rs`: keys, wheel, pointer, drag and click.

`text/atlas.rs` gets `image` and `rewrite`.

## Tests and checks

- `tab_bar/tests.rs`: the overview box sits right after the last tab and just left of `+`, and its middle hits `Hit::Overview`.
- `text/tests.rs`: `rewrite` updates pixels in place and reports the dirty rows.
- Unit tests in `layout.rs`: the row is centered when it fits, scrolls to show the front desktop when it doesn't, stays within the 1024 px cap, and hit tests correctly.
- Unit tests in `thumb.rs`: a half-covering solid, glyph density, image sampling, and that the bar is cropped.
- Shell tests in `shell/overview/tests/`, with three desktops:
  - The button opens the overview and closes it again; Esc closes it.
  - Opening asks the session nothing.
  - Every desktop gets a thumbnail after settling.
  - The accent outline is drawn around the front slot only, checked on CPU-rasterized pixels.
  - A click on a thumbnail switches and closes.
  - Arrows, Home/End and digits work.
  - Horizontal and vertical wheel and touchpad swipes switch.
  - A drag switches without clicking.
  - The `+` card opens the folder picker.
- An ignored timing test, `shell/bench/overview.rs`, measures open, settle (offscreen renders), swipe and close frames with four desktops. Run it with `cargo test --release -p aura-desktop -- --ignored --nocapture timings_overview` and put the numbers in the doc and the report.
- From `repos/aura-harness`, before shipping, run:
  - `cargo fmt --all -- --check`
  - `cargo clippy -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`

## Docs and shipping

- `repos/aura-harness/docs/desktop-overview.md`: the behavior, the decisions above, and the measured frame costs.
- A one-line component entry in `docs/design-system.md`.
- A changelog fragment, `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Start with `git_start_task` and ship with `git_ship`, which merges main first (RUS394's tab bar change may land before this).

## What could go wrong

- Painting a background tab offscreen runs its terminal UI's render. If that queues session events, the "asks nothing" test will catch it. The fix is to drain or skip them for offscreen renders.
- Storing a thumbnail can make the shared atlas start over in the middle of a frame. The overview stores everything again and marks the shell dirty, so at worst one frame shows stale glyphs. This should be rare, because thumbnails are rewritten in place.
