---
name: 'Desktops overview: no outline, bigger front desktop, slower eased zoom'
overview: Remove the accent ring from the overview, lay the row out so the desktop in front is drawn 1.4 times the size of the others (sizes gliding when the front changes), and move the zoom onto its own 350 ms cubic ease-in-out motion. All changes stay inside `crates/surface/aura-desktop/src/shell/overview/` plus its bench, doc, goldens and a changelog entry.
created_at: 2026-12-06T02:24:28Z
author: e564ae105511667609cb8f9260c602cc55d4ba48a18fe0566ee0f33738b25f44
model: claude/claude-opus-5-5
machine: aura-rus546-e564
todos:
- id: outline
  content: Remove the accent ring from style.rs, view.rs and the docs
  status: pending
- id: layout
  content: Make the front slot FRONT_SCALE larger in layout.rs, with glide-weighted sizes, front_thumb and anchor
  status: pending
- id: thumbs
  content: Front thumbnail at front_thumb; cache stores all sizes; compose draws mismatched thumbnails scaled on free zooms
  status: pending
- id: motion
  content: Add ZOOM_MOTION (350 ms CubicInOut) for the Presence, stop the glide jumping on close, update docs and bench
  status: pending
- id: tests
  content: Add layout, no-outline, bigger-front and timing tests; fix existing waits; rebless overview goldens
  status: pending
- id: ship
  content: Run fmt, clippy, tests and check_file_size, add changelog.d entry, git_ship
  status: pending
---

# Desktops overview: no outline, bigger front desktop, slower eased zoom

Remove the accent ring from the overview, lay the row out so the desktop in front is drawn 1.4 times the size of the others (sizes gliding when the front changes), and move the zoom onto its own 350 ms cubic ease-in-out motion. All changes stay inside `crates/surface/aura-desktop/src/shell/overview/` plus its bench, doc, goldens and a changelog entry.

## Todos

- [ ] Remove the accent ring from style.rs, view.rs and the docs
- [ ] Make the front slot FRONT_SCALE larger in layout.rs, with glide-weighted sizes, front_thumb and anchor
- [ ] Front thumbnail at front_thumb; cache stores all sizes; compose draws mismatched thumbnails scaled on free zooms
- [ ] Add ZOOM_MOTION (350 ms CubicInOut) for the Presence, stop the glide jumping on close, update docs and bench
- [ ] Add layout, no-outline, bigger-front and timing tests; fix existing waits; rebless overview goldens
- [ ] Run fmt, clippy, tests and check_file_size, add changelog.d entry, git_ship

<!-- end of generated header: edit below -->

## Where the overview lives today

The overview is `repos/aura-harness/crates/surface/aura-desktop/src/shell/overview/`. `mod.rs` holds the state: a zui `Presence` for opening and closing and a zui `Transition<f32>` called `glide` for the front desktop's place in the row. Both run on `aura_ui::design::FOLD_MOTION`, which is 150 ms with cubic ease-out. `layout.rs` (`Row`) gives every desktop a slot of the same size. `view.rs` builds the zui node trees, and `view::top` draws the `overview-ring` accent border around the front slot. `style.rs` defines that ring (the `RING` token, `ring()` and the `overview-ring` rule). `compose.rs` puts the scene together, using two GPU `Zoom`s of the scene while the overview opens or closes. `cache.rs` keeps one thumbnail per desktop. A thumbnail is drawn as a single `Fill::Image` quad at its own pixel size, and `Thumbs::quad` only returns it when its size matches the requested one.

The front desktop has to be bigger, and its size has to change smoothly when the front moves. A thumbnail can't be drawn at another size without a zoom. At rest the scene's two zooms are free, so a slot whose stored thumbnail is a different size from the slot gets drawn as a scaled quad on one of them.

## 1. Remove the outline

- `style.rs`: delete `RING`, `ring()`, the `overview-ring` rule and the `COLOR_ACCENT` import, and rewrite the module doc. The hover ring is muted, not the accent, and stays. Its distance from the slot keeps the same formula, `(2 * line).max(2) + line`, as a private `hover_reach` in `view.rs`, so the hover golden doesn't move.
- `view.rs`: `top` loses its `anchor` parameter and no longer draws the ring. Docs are updated.
- `compose.rs` and the module docs: stop mentioning the outline.

## 2. Draw the front desktop larger (`layout.rs`)

Add `pub const FRONT_SCALE: f32 = 1.4`. Each slot gets a weight `e = max(0, 1 - |i - at|)`: 1 for the front slot, 0 for the others, and in between for the two slots the glide is crossing. A slot's size is the small size mixed toward the big size by `e`, rounded to whole pixels. The weights always add up to the same total, so the base size doesn't change during a glide.

`Row` gains `front_thumb: (u32, u32)` (the big size) and a private `at`. `thumb` stays the size for desktops behind the front, and `pitch` stays the small width plus the gap, which is how far a drag pulls to step one desktop. The fitting changes in four places:
- The fitted width divides by `n + (FRONT_SCALE - 1) + NEW_SHARE`.
- The widest a slot can be is `min(area * MOST_SHARE, MOST_PIXELS / FRONT_SCALE)`, so the big thumbnail stays within the 1024-pixel atlas.
- The height limit divides by `FRONT_SCALE`, so the big slot plus its label fits under the bar.
- Slots are placed left to right with a gap between each, and the `+` card comes last. Every slot is centred on one middle line, `area.y + (area.height - label) / 2`, with its number right under it.
- When the row fits, it is centred. When it doesn't, it scrolls to centre the front, interpolated between the two slots around `at`, and is clamped at the ends as it is today.

`lay_out` is split into small helpers (sizes, placing the slots, scrolling) so no function goes over 50 lines. A new `Row::anchor(front)` returns `slots.get(front)`. This works with one desktop (a single big slot) and with many (the row scrolls).

## 3. Thumbnails at two sizes (`cache.rs`, `mod.rs`, `shot.rs`, `compose.rs`, `view.rs`)

- `cache.rs`: `upload` stores every kept thumbnail, whatever its size. `refused` stays keyed by the row's small size. `quad` is replaced by `stored(id, generation) -> Option<Quad>`: the thumbnail at the origin at its own size, if it is in the atlas. The quad-building code stays in this file because it is backend-exempt in the zui-only test.
- `mod.rs`: the front desktop's thumbnail is made at `row.front_thumb` (`take_thumbnails`, `thumbnail_due`). Desktops behind it are shot at `row.thumb`, as now (`next_shot`, `shot.rs`). A desktop that leaves the front keeps its big thumbnail until it is shot again at the small size.
- `compose.rs`: each slot is shown in one of three ways: a thumbnail whose size matches the slot, a scaled thumbnail, or a numbered placeholder. Only when the overview is not zooming, up to two slots whose stored thumbnail is a different size are scaled. Their quad is pushed after the row's quads, and each gets a `Zoom` from its own size into the slot (`zooms[0]` and `zooms[1]`). Any further mismatched slots, and any during the zoom, show placeholders for the frame or two until their thumbnail is redone. `Look.at` is removed. The zoom's anchor becomes `row.anchor(look.front)`, the front's slot as currently laid out. `backdrop()` becomes `pub(super)` so tests can use it.
- `view::row` takes a `shown(index)` callback in place of `thumbed(id)`. It draws the image node only for an exact match and leaves a scaled slot empty.
- `follow_front` no longer jumps the glide while closing. A desktop picked by a click grows from the slot it is drawn in rather than from a slot that has just been resized. `open_overview` still jumps the glide to the front.

## 4. Slower, eased zoom (`mod.rs`)

Add `pub(super) const ZOOM_MOTION: MotionSpec = MotionSpec::new(Duration::from_millis(350), Easing::CubicInOut)` using `zui::motion::{Easing, MotionSpec}`. The `Presence` runs on it, so closing (the zoom back in) uses the same duration and curve. Turning round midway uses the curve's inverse, which is already supported for ease-in-out. The glide stays on `FOLD_MOTION`. Cubic ease-out starts fast, which handles repeated arrow keys without lag.

The module docs, `docs/desktop-overview.md` (the opening, row, switching and Decisions bullets) and the bench give the reason. 350 ms is about twice the old 150 ms and close to what desktop overview views use. Ease-in-out starts and ends gently, so the zoom no longer snaps on its first frame. `shell/bench/overview.rs` `zoom_frames` runs for the zoom's duration plus one frame, not a fixed 10 frames.

## 5. Tests

- `layout.rs` gets table-driven unit tests:
  - For 1, 2, 3, 5 and 12 desktops in two window sizes, the front slot is `FRONT_SCALE` times the others (within a pixel), no two slots overlap, the `+` card comes after the last slot, every slot and its label fit in the area vertically, and `front_thumb` is at most the atlas width.
  - With `at = 0.5`, slots 0 and 1 are the same size, between small and big, and slot 2 is small.
  - The existing tests are adjusted: centring on the middle line, and `thumb` being the small size.
- `tests/picture.rs`:
  - Replace the accent-outline test with "nothing is drawn round the desktop in front". After switching to desktop 2 and settling, a row of pixels 3 px above each slot and a column 3 px left of it match `backdrop()` (within 2 levels).
  - Add "the desktop in front is drawn larger": the front slot is wider and taller than the others, and the scene draws its image quad at `row.front_thumb`.
  - The thumbnail test expects the big size for the front desktop and the small size for the others.
- `tests/zoom.rs` gets a timing test on the fixed clock. 10% into `ZOOM_MOTION.duration` openness is under 0.02 (gentle start). At 50% it is 0.5 ± 0.02. At 90% it is above 0.97 and still not at rest. After the full duration it is at rest. Closing follows the same curve back (0.5 at half time). It also asserts the spec is 350 ms `CubicInOut`. `turning_round_midway` turns at half the duration, not at 48 ms. The closing test asserts the row zoom starts from the slot the desktop was drawn in.
- `tests/mod.rs` gets `const SETTLE` (the zoom's duration plus 50 ms), which replaces the hard-coded `300 ms` waits in the overview tests. `golden.rs` and `hits.rs` drop `Look.at`.
- The five `overview-*` goldens are re-blessed with `AURA_DESKTOP_BLESS=1 cargo test -p aura-desktop the_overview_row_looks_as_ever` and checked by viewing the PNGs.

## 6. Ship

Run from `repos/aura-harness`:
- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-desktop` (the integration tests included)
- `cargo test -p aura-ui`
- `bash scripts/check_file_size.sh`

If `layout.rs` passes 500 lines, its tests move to `layout/tests.rs`. Add `repos/aura-harness/changelog.d/desktops-overview-no-green-outline-bigge-rus546.md`, named after the working branch, under "Changed". Then `git_ship`.

## What could go wrong

- If the atlas refuses the thumbnails, they show as placeholders, as they do today.
- Mismatched thumbnails beyond the two zooms show placeholders for a frame or two. This only happens when switching fast.
- Other members are editing other parts of `aura-desktop`. This change stays inside `shell/overview/`, `shell/bench/overview.rs`, `src/golden/overview-*.png` and `docs/desktop-overview.md`.
