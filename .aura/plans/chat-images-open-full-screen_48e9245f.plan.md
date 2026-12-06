---
name: Chat images open full screen
overview: 'On the desktop, a click on an image in a chat message (channel chat or a member''s chat) opens a full-window lightbox: the image fitted to the window over a dimmed backdrop, fading in and out on the app''s fold motion, closed by Escape or a click off the image. Inline thumbnails lose their gray box, take the image''s own aspect ratio, get a thin border that hugs the image, and light up under the pointer.'
created_at: 2026-12-05T00:55:52Z
author: 13bf72ad2573b29bfedc10cc105ae24c231d771a2903e59e1349464cbd2e1790
model: claude/claude-opus-5-5
machine: aura-rus416-13bf
todos:
- id: app-handover
  content: Hosted viewer draws no grid modal, hands over the whole screen; add App::close_image_viewer; update viewer_tests
  status: pending
- id: thumbs
  content: Aspect-sized thumbnails from header dimensions, no fill, 1px border on the drawn image, hover border and veil, attach tests
  status: pending
- id: lightbox
  content: 'Desktop lightbox: fit, veil, caption, FoldMotion open/close, pointer interception, pacing, unit tests'
  status: pending
- id: chat-tests
  content: 'Pointer tests: channel and member chat open, Esc and outside click close, no selection or other actions on click'
  status: pending
- id: docs
  content: Design system, native-chat doc decision 11, STYLEGUIDE check, changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Chat images open full screen

On the desktop, a click on an image in a chat message (channel chat or a member's chat) opens a full-window lightbox: the image fitted to the window over a dimmed backdrop, fading in and out on the app's fold motion, closed by Escape or a click off the image. Inline thumbnails lose their gray box, take the image's own aspect ratio, get a thin border that hugs the image, and light up under the pointer.

## Todos

- [ ] Hosted viewer draws no grid modal, hands over the whole screen; add App::close_image_viewer; update viewer_tests
- [ ] Aspect-sized thumbnails from header dimensions, no fill, 1px border on the drawn image, hover border and veil, attach tests
- [ ] Desktop lightbox: fit, veil, caption, FoldMotion open/close, pointer interception, pacing, unit tests
- [ ] Pointer tests: channel and member chat open, Esc and outside click close, no selection or other actions on click
- [ ] Design system, native-chat doc decision 11, STYLEGUIDE check, changelog fragment
- [ ] fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## What exists today

The app already has an image viewer (RUS386): `Dialog::Image` in `crates/ui/aura-ui-terminal/src/app/images/viewer.rs` keeps the gallery, keys (Left/Right/Home/End, Esc/q/Enter, `o`) and closing; `renderer/modals/image.rs` draws it as a bordered `Modal` that empties the whole screen (`components/modal/backdrop.rs`), and hands the image to the desktop as `HostedImage` (`App::hosted_image`). The desktop paints the original, shrunk with Lanczos3 and never enlarged, from a texture of its own (`crates/surface/aura-desktop/src/viewer/`, `paint/mod.rs` around `self.viewer.paint`).

A click on a sent image in the native chat already reaches it: `chat/attach.rs` records a `SpotKind::Attachment`, `chat/hits.rs` maps it to `ChatAction::OpenAttachment`, `shell/pointer/chat.rs::press_chat` runs it before any text selection starts, and `App::open_attachment` opens the gallery. The channel's chat is the coordinator's chat with posts merged in, and a member's chat is that member's chat in the same panel (`app/apps/channel_member_chat.rs`), so both go through this path. Tests cover a plain chat only (`shell/pointer/tests/native_chat.rs`, `image_viewer.rs`), not a channel or member chat.

What the request asks for and the app lacks: the image over a **dimmed** view of the app rather than an emptied screen, an open and close animation, a hover state on the thumbnail, and (second request) a thumbnail without the gray 6-row, 4:3 box (`THUMB_ROWS`, `THUMB_ASPECT`, the `card` fill in `chat/attach.rs::thumbnail`).

So the plan reuses the viewer's state and decoding and changes only how the desktop presents it. The terminal keeps its modal as it is.

## Decisions

- **Reuse, don't rebuild.** The App's gallery stays the one source of truth for what is open, which image, and the keys. The desktop draws a lightbox instead of the grid modal when the chat is hosted.
- **Never enlarged.** "As large as it fits" means shrunk to fit the window with its aspect ratio kept; an image smaller than that shows at its own pixels, centered, as the design system already decides (upscaling a screenshot only blurs it).
- **Backdrop.** Black at about 72% opacity over the whole window, tab bar included, so the chat stays visible but recedes. The image fits inside the window inset by two cell heights on every side.
- **Caption instead of the modal's borders.** Under the image, one muted line: name, `n of N` when there are several, type and size (`GalleryImage::info`). No close button: Escape and a click off the image close it, as asked. Left/Right still step.
- **Motion.** Opening and closing run on `FoldMotion` (`FOLD`, 150 ms, cubic ease-out), the way the overview fades its backdrop: the veil and the picture fade in together, and closing runs it in reverse with the last image kept until it finishes. The texture is drawn texel for pixel, so there is no zoom-from-thumbnail.
- **Thumbnails.** An image's box is its own aspect ratio, at most 6 rows tall and at most twice that wide (and the text width), never larger than the image. Its pixel size is read from the encoded header (`image::ImageReader::into_dimensions`, cheap, cached by key in `Thumbs`) so the block never jumps when the decode lands. No fill behind it; a 1 px border in `faint` sits just outside the drawn image. File cards keep their card look.
- **Hover.** Under the pointer the border turns `muted` and a veil of the text colour at about 10% alpha lies over the image. The cursor is already the hand there.
- **Loading.** Before its pixels come, an image shows the border and the image icon at its final size, no fill.

## App side: hand over the whole screen

In `renderer/modals/image.rs::render`, when `app.host_chat()` is on, draw nothing on the grid: no `Modal`, no backdrop, no bottom line. Set `gallery.hosted = Some(HostedImage { body: screen, .. })` with the screen area, clear the button rects, and return `None` for the modal area so a stray press that reaches the App still closes it. The chat underneath keeps its cells, so `take_chat_marks` keeps handing the conversation to the desktop to paint under the veil. The terminal path is unchanged.

Add `App::close_image_viewer()` (public, closes `Dialog::Image` only) for the desktop's outside click. Update `app/images/viewer_tests.rs`: hosted, the chat's cells are not emptied and `hosted_image().body` is the screen; not hosted, the modal is drawn as before.

## Desktop: the lightbox

Add `viewer/lightbox.rs` (the `viewer/` module, with tests in `viewer/tests.rs` or a `viewer/tests/` folder to stay under 500 lines). It holds the phase (`Opening(FoldMotion)`, `Open`, `Closing(FoldMotion)`, `Closed`) like `shell/overview/mod.rs`, the image being shown, and the picture rect of the last frame. Key pure functions, unit tested with fixed `Instant`s:

```rust
/// The rect `image` (pixels) takes in `area`: shrunk to fit, aspect kept, never enlarged, centered.
pub fn fit(image: (u32, u32), area: Rectangle) -> Rectangle;
/// How far open at `now`, 0 to 1.
pub fn openness(&self, now: Instant) -> f32;
```

`Painter::show_image` feeds it the App's `HostedImage` each frame: `Some` after `None` starts opening; `None` after `Some` starts closing with the last image. In `paint/mod.rs`, instead of painting the picture into the modal's body, the lightbox pushes onto `self.top`: a veil quad over the whole window with alpha `0.72 * openness`, the picture quad from `ImageViewer` asked at the fitted size (a new `ImageViewer::paint_at(image, rect, alpha)` beside or instead of `paint`, quad colour alpha scaled by openness; the shader multiplies it in), the image icon while it loads, and the caption. `shell/pacing.rs` keeps frames coming while the lightbox moves.

Pointer, in `shell/pointer/mod.rs`: while the lightbox is open or opening, `pointer_moved` lights nothing in the chat or grid (cursor is the arrow) and `button` presses are the lightbox's: on the picture nothing happens, anywhere else `tui.close_image_viewer()`. Releases still pass so the press that opened it ends cleanly (`release_chat`). The wheel is taken and does nothing. Keys already go to the App's dialog first, so Escape closes the viewer, not a member's chat.

## Thumbnails in messages

Convert `chat/attach.rs` to `chat/attach/mod.rs` plus `chat/attach/tests.rs`. `size_of` takes the image's dimensions from `pen.thumbs.dimensions(&item.key, bytes)` (new, cached `FxHashMap<u64, Option<(u32, u32)>>` in `chat/thumbs.rs`) and fits them to the max box; unknown dimensions fall back to the old box. `thumbnail` draws no fill, draws the decoded thumb centered, and four 1 px quads around the drawn quad's own rect; the `Spot` takes that drawn rect so the hit area, the border and the hover all match. `placeholder` drops its fill for the border and icon.

Hover: add `hovered_image: Option<(u64, usize)>` to `ChatCanvas` (`chat/paint.rs`) and `ChatInputs` (`shell/refresh.rs`), from a new `Shell::chat_image_hover` in `shell/pointer/chat.rs` (an `Attachment` hit whose item is an image). `chat/paint/marks.rs` gets `light_image`, which, like `light_plan`, draws the muted border and the veil over the attachment's spot when its block is on screen and nothing folds.

## Tests

- `viewer` unit tests: `fit` for a wide, a tall and a small image (fills width, fills height, 1:1 centered), and `openness` across opening, open and closing at fixed instants.
- `shell/pointer/tests/image_viewer.rs` (updated) and a new `shell/pointer/tests/chat_images.rs`: in a channel's chat and in a member's chat, clicking a sent image opens the viewer; the frame has a veil over the whole window and the picture inside the window's margins with its aspect kept; Escape closes; a click off the image closes; a click on the image keeps it open; after closing the picture fades and is gone once `FOLD` has passed; a press on the thumbnail followed by a drag and release selects no text, copies nothing, opens no link and folds nothing. Register the new module in `shell/pointer/tests/mod.rs`.
- `chat/attach/tests.rs`: a wide image's box has the image's aspect (no letterbox); the border's inner edges equal the drawn image quad; no solid quad lies behind the image; the hover adds the muted border and veil.
- If the channel or member test fails, fix the cause in the click path (for example the block id not matching the gallery's message id) with that test as the regression.

## Docs and changelog

- `docs/design-system.md`: the Image viewer entry and its decisions (desktop lightbox, dimmed backdrop, fade on `FoldMotion`, caption, close by Esc or a click off the image; terminal unchanged), and a note on chat image thumbnails (aspect-sized, no fill, 1 px `faint` border, hover). Check `crates/ui/aura-ui-terminal/STYLEGUIDE.md` for a thumbnail note and align it.
- `docs/desktop-native-chat.md` decision 11: an image's pixel size is now read from its header on the window thread for layout.
- `changelog.d/chat-images-open-full-screen-rus416.md` under `repos/aura-harness/`.

## What could go wrong

- Others are editing nearby: RUS405 (chat padding, scrolling), RUS407 (input image preview, likely `chat/input.rs` and `Thumbs::get_by`, which this leaves as is), RUS408 (drag-select in `shell/pointer/chat_select.rs`, which this does not touch). The queue will flag overlaps in `shell/refresh.rs` or `chat/paint.rs`.
- Existing tests that assert the old thumbnail size or the modal body (`image_viewer.rs`, `chat/tests.rs`, snapshot tests) need updating to the new sizes, not loosening.
- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`.
