---
name: 'Desktop overview: scale desktops down and back up on the GPU'
overview: 'Make the desktop overview (the "desktop switcher", `aura-desktop/src/shell/overview/`) actually zoom: the live desktop shrinks into its slot and the row of desktops scales in with it, then grows back on selection. Scaling happens in the quad shader through a per-frame transform uniform, so animation frames reuse the same quads and upload almost nothing.'
created_at: 2026-12-05T15:33:50Z
author: daa878773d5db883f46caa6746a9b98b92f8a75dfb7b75b86118476d4288b0fb
model: claude/claude-opus-5-5
machine: aura-rus469-daa8
todos:
- id: baseline
  content: Build release and record timings_overview on main before any change
  status: pending
- id: zoom-type
  content: Add Scene::zooms and scene/zoom.rs (Zoom, transform, MOST_ZOOMS); fix Scene literals
  status: pending
- id: gpu
  content: Shader zoom path, uniform encoding and 112-byte frame buffer in gpu/; split gpu tests, add parity and layout tests
  status: pending
- id: raster
  content: Split raster.rs into raster/ and port the zoom coverage and sampling to raster/zoom.rs with tests
  status: pending
- id: overview
  content: Compose live and row zooms, skip front thumb while zoomed, reversible motion, reuse Row/ids/Layers
  status: pending
- id: overview-tests
  content: 'Add shell/overview/tests/zoom.rs: zoom rects over time, continuity on reversal, rest frame unchanged'
  status: pending
- id: bench-docs
  content: Extend the overview bench, measure after, update docs/desktop-overview.md and add the changelog entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, check_file_size.sh, aura-desktop tests and lavapipe gpu tests, then git_ship
  status: pending
---

# Desktop overview: scale desktops down and back up on the GPU

Make the desktop overview (the "desktop switcher", `aura-desktop/src/shell/overview/`) actually zoom: the live desktop shrinks into its slot and the row of desktops scales in with it, then grows back on selection. Scaling happens in the quad shader through a per-frame transform uniform, so animation frames reuse the same quads and upload almost nothing.

## Todos

- [ ] Build release and record timings_overview on main before any change
- [ ] Add Scene::zooms and scene/zoom.rs (Zoom, transform, MOST_ZOOMS); fix Scene literals
- [ ] Shader zoom path, uniform encoding and 112-byte frame buffer in gpu/; split gpu tests, add parity and layout tests
- [ ] Split raster.rs into raster/ and port the zoom coverage and sampling to raster/zoom.rs with tests
- [ ] Compose live and row zooms, skip front thumb while zoomed, reversible motion, reuse Row/ids/Layers
- [ ] Add shell/overview/tests/zoom.rs: zoom rects over time, continuity on reversal, rest frame unchanged
- [ ] Extend the overview bench, measure after, update docs/desktop-overview.md and add the changelog entry
- [ ] fmt, clippy -D warnings, check_file_size.sh, aura-desktop tests and lavapipe gpu tests, then git_ship

<!-- end of generated header: edit below -->

## Which switcher, and how it animates today

"Desktop switcher" is the desktop app's **overview** (`crates/surface/aura-desktop/src/shell/overview/`, design in `docs/desktop-overview.md`): the box left of the tab bar's `+` zooms the window out to a row of every desktop (tab). The terminal UI has no counterpart, so this is the only candidate.

Today nothing actually scales. Opening fades an opaque backdrop over the live desktop and shrinks only the accent outline from the whole area to the front slot; thumbnails fade in at their final slots. The doc says why: a `Quad` is whole pixels and the shader reads the atlas texel for pixel (`quad.wgsl`), so "a live desktop can't just be drawn scaled down". Closing mid-opening also restarts the motion from fully open (`close_overview` uses `FoldMotion::starting`), which makes the picture jump.

## How the scaling will work

A scene gets up to two **zooms**: a run of its quads, the rectangle they are laid out in, the rectangle to draw that into, and a clip. Both the GPU and the CPU rasterizer honor them, so the quads themselves never change during the animation; only a 112-byte uniform does.

- `src/scene/zoom.rs` (new, `scene.rs` is at 484 lines): `pub struct Zoom { first: u32, end: u32, from: CellPx, to: CellPx, clip: CellPx }` in 256ths of a pixel so `Scene` stays `Eq`, plus `Zoom::transform()` giving scale, offset and clip in pixels for both renderers. `Scene` gains `pub zooms: [Option<Zoom>; MOST_ZOOMS]` (2, no allocation); `Scene::begin` clears it. The `Scene { .. }` literal in `thumb.rs` tests gets the field.
- **Shader** (`src/quad.wgsl`): the `Frame` uniform grows to size plus two zoom records (range, scale and offset, clip). The vertex shader checks `@builtin(instance_index)` against each range; a zoomed quad is mapped to screen, intersected with the clip (culled when empty), and covers the whole pixels it touches. Flat varyings carry the clipped screen bounds, the scale and the quad's texel origin. The fragment shader, for zoomed quads only, multiplies by box coverage of the pixel against the bounds (the same `overlap` math `thumb.rs` uses, so thin lines fade instead of flickering), takes `min` with a scaled rounded-corner cover, and reads textures with an n×n box of `textureLoad` taps over the pixel's footprint (n = ceil(1/scale), at most 4) when shrinking, or bilinear from 4 taps when enlarging. Unzoomed quads take exactly today's path, so every existing frame is unchanged.
- **GPU plumbing** (`src/gpu/frame.rs`, `src/gpu/setup.rs`): `upload_frame_size` becomes `upload_frame(size, &scene.zooms)`, encoding the uniform from `Zoom::transform`; the frame buffer grows to 112 bytes. Still one instanced draw. Because the zoom is not in the instance bytes, `changed_runs` uploads nothing for the live desktop between animation frames.
- **CPU rasterizer**: split `src/raster.rs` (461 lines) into `src/raster/mod.rs`, `src/raster/tests.rs` and `src/raster/zoom.rs`. `paint_band` sends quads inside a zoom's range to `zoom::paint_quad`, a direct port of the shader's coverage, rounded cover and tap sampling, cut to the band's rows. This keeps the no-GPU path and the test snapshots (`Stage::pixels`) honest.

## What the overview draws while it opens and closes

`compose.rs` builds the frame in three runs. The anchor is the front slot at the glide's position, and `cur = snap(mix_rect(area, anchor, open))`.

```mermaid
flowchart LR
  A["zoom 0: live desktop<br/>bg quad + live.quads<br/>area -> cur, clip cur"] --> B["zoom 1: the row<br/>thumbnails, placeholders, + card, numbers<br/>anchor -> cur, clip area"]
  B --> C["unzoomed: accent outline,<br/>tab bar and its glyphs"]
```

- The backdrop is the scene's background throughout. At open = 0 the live desktop fills the area and the row is magnified around it, off screen, so the first frame looks like the plain desktop; at open = 1 the row is at its laid-out size.
- The live desktop's background, which is the scene's clear color and not a quad, goes in as the first zoomed quad. Live quads above the bar are clipped away and the overview's own tab bar is drawn on top as today.
- The neighbours slide in from the sides as they shrink, fading as today. The front desktop's thumbnail is skipped while the live zoom covers its slot.
- At `Phase::Open` there are no zooms and the frame is exactly today's (thumbnail quads), so the overview at rest, switching, hover and hit-testing behave as before.
- Closing runs the same in reverse, growing the picked desktop from its (gliding) slot to the whole area.
- Reversing mid-motion keeps continuity: `close_overview` turns `Opening(m)` into `Closing(m.reversed(now))` and `open_overview` turns `Closing(m)` into `Opening(m.reversed(now))`, so openness doesn't jump.

## Keeping each frame cheap

- Per animation frame the CPU only composes: a memcpy of the live quads (as today), a handful of row and outline quads, and two `Zoom` values. No re-tessellation, no shrinking, no atlas upload; the front thumbnail is still shrunk once on the first frame as today.
- `Row::of` allocates and lays out every frame. It becomes `Row::lay_out(&mut self, ..)`, which reuses `slots` and returns early when area, count, glide position and label height are unchanged.
- The per-frame `ids` vectors in `take_thumbnails` and `compose_overview` become one reused scratch `Vec<u64>` on `Overview`; the `Layers` built in `draw` become reused fields; number labels format into a stack buffer instead of `to_string()`.

## Measuring

Before touching code, run `cargo test --release -p aura-desktop -- --ignored --nocapture timings_overview` on main and keep the numbers. Extend `shell/bench/overview.rs` to report the worst frame across opening and closing together, and the CPU rasterizer's time for an opening frame (this VM has no GPU, so that is the path it draws with). Run again after and put both in the report and in the doc's "Measured frame cost" table.

## Tests (fixed clock, `stage.now` stepped, no sleeps)

- `scene/zoom.rs`: transform of a known zoom (scale, offset, clip) and round trip of rectangles through 256ths.
- `raster/zoom.rs` tests: a solid quad zoomed by 0.5 lands where expected with fractional coverage on its edges, the clip cuts it, a 2×2 checker mask zoomed by 0.5 averages to half coverage, a culled quad paints nothing, and banded painting equals whole painting with a zoom.
- `gpu/tests.rs` (split into `gpu/tests/mod.rs` plus `gpu/tests/zoom.rs`, as it is at 488 lines): an ignored GPU-vs-CPU parity test of a zoomed frame, run here on lavapipe; and a unit test of the uniform's byte layout.
- `shell/overview/tests/zoom.rs`: one frame into opening has zoom 0 with `to` inside the area and larger than the slot, its run starting with the background quad; the zoom's width shrinks every frame while opening and grows every frame while closing; after 300 ms there are no zooms and the front thumbnail quad is drawn; closing ends with the overview gone and the desktop it picked in front; closing 50 ms into opening keeps openness continuous (and reopening during closing); the first opening frame's raster matches the plain desktop under the bar.
- Existing overview, raster, gpu and layout tests keep passing unchanged.

## Shipping

Update `docs/desktop-overview.md` (opening and closing description, "How it stays fast", measured table, and the decision about scaling). Add `repos/aura-harness/changelog.d/desktop-switcher-smooth-scale-down-trans-rus469.md` under `Changed`. Run `cargo fmt`, `cargo clippy -p aura-desktop --all-targets -- -D warnings`, `bash scripts/check_file_size.sh` and `cargo test -p aura-desktop` from `repos/aura-harness`, plus the ignored gpu tests on lavapipe, then `git_ship`.

## Risks

- Shader inter-stage varyings grow from 11 to about 18 components, inside the WebGL2 downlevel limit of 31 the device asks for.
- GPU and CPU differ slightly in float rounding for zoomed textures; the parity test allows 2 levels for zoomed frames instead of 1.
- Upscaled neighbour thumbnails early in the opening are bilinear and soft; they are mostly off screen and fading in then.
