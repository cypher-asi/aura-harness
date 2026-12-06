---
name: Slide the ATTACHED strip up on the fold motion
overview: Make the ATTACHED strip (the image preview over the chat input) slide up when something is attached and slide back down when the last attachment goes. It uses the same FoldMotion (FOLD, 150 ms, cubic ease-out) and the same quad-moving technique as the input-box slide. This covers the agent chat, the channel chat and a member's chat.
created_at: 2026-12-05T00:45:24Z
author: 4284006471a74c95d57b25a800b061170e032c4b40d8290750e55fe6b9cd2eb5
model: claude/claude-opus-5-5
machine: aura-rus407-4284
todos:
- id: app-strip
  content: Record the ATTACHED strip's box as App::attached_strip() and test it in input_overlays.rs
  status: pending
- id: paint-strip
  content: Add paint/strip_slide.rs (StripPlace, band, slide) with strip_slide_tests.rs
  status: pending
- id: shell-strip
  content: Add shell/strip_slide.rs (StripSlides) and wire it into refresh.rs and shell/mod.rs
  status: pending
- id: shell-tests
  content: Add shell/pointer/tests/strip_slide.rs covering agent, channel and member chats, close, reversal and at-once cases
  status: pending
- id: docs
  content: Update design-system.md, COLLAPSIBLES.md and STYLEGUIDE.md, and add a changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy, the crates' tests and the file-size check, then git_ship
  status: pending
---

# Slide the ATTACHED strip up on the fold motion

Make the ATTACHED strip (the image preview over the chat input) slide up when something is attached and slide back down when the last attachment goes. It uses the same FoldMotion (FOLD, 150 ms, cubic ease-out) and the same quad-moving technique as the input-box slide. This covers the agent chat, the channel chat and a member's chat.

## Todos

- [ ] Record the ATTACHED strip's box as App::attached_strip() and test it in input_overlays.rs
- [ ] Add paint/strip_slide.rs (StripPlace, band, slide) with strip_slide_tests.rs
- [ ] Add shell/strip_slide.rs (StripSlides) and wire it into refresh.rs and shell/mod.rs
- [ ] Add shell/pointer/tests/strip_slide.rs covering agent, channel and member chats, close, reversal and at-once cases
- [ ] Update design-system.md, COLLAPSIBLES.md and STYLEGUIDE.md, and add a changelog fragment
- [ ] Run fmt, clippy, the crates' tests and the file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The image preview is the ATTACHED strip. `render_pending_images` in `crates/ui/aura-ui-terminal/src/renderer/images.rs` draws it as a bordered box over the bottom rows of the chat panel. Every chat that has an input goes through this one call from `render_chat_overlays`: an agent's chat, a channel's chat and a member's chat. With the chat hosted, the desktop paints the strip's thumbnails as pixels (`aura-desktop/src/chat/input.rs`). The box, the captions and the remove buttons stay in the grid cells. The strip appears and disappears on a single frame.

Every other panel that slides up or down on the desktop uses the design system's one motion, `aura_ui::design::FoldMotion`: `FOLD`, 150 ms, eased by `fold_progress` (cubic ease-out), and the same speed both ways. The drawers under the chat fold open and closed on it. The input box slides out and back on it when the chat switches between CHAT and TERMINAL (`shell/input_slide.rs`, `paint/input_slide.rs`). Those panels also animate when they close, so the strip will slide back down when it goes. The terminal UI switches at once in every one of these cases, and it will do the same here.

## The approach: reuse the input slide's technique

The input slide is the closest match. It does not change the App's layout. Instead, after the frame is painted, it moves the quads already painted, using `Quad::lowered` and `Quad::clipped`. It keeps a "band" of quads from the last frame that drew the box, so the box can still slide out after the App has stopped drawing it. The strip slide will be built the same way:

- **App side (aura-ui-terminal).** Record where the strip was drawn each frame: `App::attached_strip() -> Option<Rect>`, the strip's full box in cells, and `None` when it is not drawn. Store it next to `pending_image_areas` in `app/chat_view.rs`, set it in both branches of `render_pending_images`, and clear it in `render_chat_overlays` when it returns early off Home. The desktop already reads `App::attached_count()` to know whether anything is waiting.
- **Paint side (aura-desktop `paint/strip_slide.rs`).** `StripPlace::of(view, area)` turns the strip's cells into window pixels, using `row_top`, `PanelColumns` and the `─` stroke as `InputPlace::of` does. The moving rows are the strip's rows above its bottom row; the bottom row stays where the frame painted it. `band(quads)` takes the quads whose middle is in those rows and columns. `slide(quads, kept, shows_strip, hidden)` places the dividing line at `top + (stroke - top) * hidden`. The strip's quads are lowered to that line and cut at the bottom border's stroke. The chat that was under the strip is cut to the part above the line. Each band comes from this frame when the frame draws it, and otherwise from the band the slide kept.
- **Shell side (aura-desktop `shell/strip_slide.rs`).** `StripSlides` works like `InputSlides`. It remembers what the last frame showed: the tab, the agent or channel, the chat tab, the grid size, the strip's place and whether anything was waiting. It then decides whether to start, reverse, continue or drop a slide. `before_paint` runs ahead of `input_slides.paint` in `shell/refresh.rs::paint_frame`, and `after_paint` runs after it. `shell/mod.rs` gets a `strip_slides` field and adds `self.dirty |= self.strip_slides.sliding(now)`.

## When the strip slides and when it shows at once

| Change between two frames | What happens |
|---|---|
| Something attached (paste, drop, `+`, `/attach`) where nothing was waiting before | The strip slides up from behind its bottom border over `FOLD`, from hidden 1 to 0. The chat under it is the last frame's chat. |
| The last attachment removed, or the message sent with its attachments | The strip slides down behind its bottom border, from hidden 0 to 1, using the band kept from the last frame that drew it. |
| The strip opens while it is still closing, or closes while it is still opening | A new `FOLD` starts from where the strip is drawn, keeping both bands, so nothing jumps. |
| Another tab, agent or channel, a CHAT/TERMINAL switch, a resize, the detail view hiding the strip while attachments still wait, or the strip changing size part way | The new layout shows at once and any running slide is dropped. |
| The slide has run past `FOLD` | The slide is dropped before the frame is painted, so the frame at rest is the plain one. |

While a slide runs, each frame updates the band it draws: the strip band while the strip is shown, the chat band while it is not. A thumbnail that finishes decoding during the slide, or a reply streaming in, then shows on the next frame.

## Tests (deterministic, no sleeps)

- **aura-ui-terminal**, in `renderer/tests/input_overlays.rs`: `attached_strip()` is the drawn box after an image is attached, `None` before that and after it is removed, and `None` while the detail view covers the chat.
- **aura-desktop paint unit tests**, in `paint/strip_slide_tests.rs`, built on synthetic buffers like `input_slide_tests.rs`. At hidden 0 the result is the strip frame. At hidden 1 the moving rows are the under frame. At hidden 1/3 the strip's colour starts at the line and the chat's colour is above it. The bottom row and everything outside the strip's columns never move.
- **aura-desktop shell tests**, in `shell/pointer/tests/strip_slide.rs`, driven by `stage.now` in steps of `FOLD / 3`. They read the strip's top border pixel row from the painted scene, as `input_slide.rs` reads the rule:
  - In an agent's chat (the `native()` stage), a channel's chat and a member's chat (the MEMBERS row clicked, `member_chat().is_some()`), attaching an image starts with the top border at the bottom. A third of the way in, it has travelled more than half the way (eased out). At `FOLD` it is in place, `sliding` is false, `dirty()` is false and the frame matches `afresh` through the `at_rest` helper.
  - Removing the last image slides the strip down and ends at the plain frame.
  - Reversing part way turns the strip round with no jump of more than 1 px.
  - Another agent part way through, or opening the detail view, drops the slide at once.
- Move `channel_stage` and `at_rest` from `input_slide.rs` to `pub(super)` (or into `support.rs`) so both test files share them.

## Docs and changelog

- `docs/design-system.md` gets an **Attached strip slide** bullet after **Input slide**, covering the motion, when it runs, when it shows at once, the files involved and the tests.
- `crates/ui/aura-ui-terminal/COLLAPSIBLES.md` lists the strip under "Not folds" (it slides up and down on `FoldMotion`) and lists its tests.
- `STYLEGUIDE.md` gets one sentence in the Folds paragraph saying the ATTACHED strip slides on the same motion.
- A changelog fragment, `repos/aura-harness/changelog.d/<branch suffix>.md`, under `##### Changed`.

## What could go wrong

- When the strip opens, the chat under it comes from the last frame, so a reply streaming during those 150 ms shows one frame late in that area. This is acceptable, and it is the same trade-off the input slide's kept band makes.
- Thumbnail image quads are taller than a row, so band membership is decided by a quad's middle, not by a row-height limit. Tall chat quads such as the scrollbar stay put in both frames as long as their middle is outside the moving rows.
- `shell/mod.rs` has 474 lines, so the wiring has to stay to a few lines to keep it under 500. The new modules stay small, with their tests in separate files.
