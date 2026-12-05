---
name: Full-quality image viewer modal with arrow navigation
overview: Store a thumbnail next to every uploaded image's original, and replace the low-quality image view over the chat panel with one centered image-viewer modal (X, Esc, click outside, left/right arrows that stop at the ends). The desktop paints the full-quality original at native pixel resolution from a dedicated GPU texture.
created_at: 2026-12-04T19:06:09Z
author: 16617899d862ce84282c0736f50b7819032f6a8f9b03303e8aaee14775c5e328
model: claude/claude-opus-5-5
machine: aura-rus386-1661
todos:
- id: branch
  content: Start the task branch, merge origin/main, check for the shared Modal close button
  status: pending
- id: store-thumbs
  content: 'exec-tools: put_thumbnail/local_thumbnail with hidden .<name>.thumb.png, confined writes, tests'
  status: pending
- id: app-thumbs
  content: 'aura-app: encode_thumbnail (image dep, 512px, no upscale), write in stage_in, reload prefers thumbnail; hakari; tests'
  status: pending
- id: gallery
  content: 'aura-ui-terminal: Gallery/GalleryImage/ImageSource, Dialog::Image, keys, clicks, stop-at-ends navigation'
  status: pending
- id: open-paths
  content: Route open_image_at and open_attachment to the viewer; remove DetailView::Image
  status: pending
- id: modal-render
  content: Render the full-size modal with X, n of N, ‹ › buttons; terminal image lines and Kitty placement; hosted_image hand-over; help text
  status: pending
- id: app-tests
  content: 'App tests: open from sent and pending, close by Esc/X/outside, arrows with both ends, hand-over'
  status: pending
- id: desktop-picture
  content: 'Desktop: Picture in scene, Fill::Picture, shader binding 2, gpu/picture.rs, raster support'
  status: pending
- id: desktop-viewer
  content: 'Desktop: viewer worker (file then bytes, Lanczos3, never upscale), paint quad, pacing, refresh wiring'
  status: pending
- id: desktop-tests
  content: 'Desktop tests: fit math, decode fallback, raster picture, shell click-open-arrow-close'
  status: pending
- id: docs
  content: Update docs/attachments.md, docs/design-system.md decisions, add changelog.d fragment
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, crate tests, file-size check; git_ship through the merge queue
  status: pending
---

# Full-quality image viewer modal with arrow navigation

Store a thumbnail next to every uploaded image's original, and replace the low-quality image view over the chat panel with one centered image-viewer modal (X, Esc, click outside, left/right arrows that stop at the ends). The desktop paints the full-quality original at native pixel resolution from a dedicated GPU texture.

## Todos

- [ ] Start the task branch, merge origin/main, check for the shared Modal close button
- [ ] exec-tools: put_thumbnail/local_thumbnail with hidden .<name>.thumb.png, confined writes, tests
- [ ] aura-app: encode_thumbnail (image dep, 512px, no upscale), write in stage_in, reload prefers thumbnail; hakari; tests
- [ ] aura-ui-terminal: Gallery/GalleryImage/ImageSource, Dialog::Image, keys, clicks, stop-at-ends navigation
- [ ] Route open_image_at and open_attachment to the viewer; remove DetailView::Image
- [ ] Render the full-size modal with X, n of N, ‹ › buttons; terminal image lines and Kitty placement; hosted_image hand-over; help text
- [ ] App tests: open from sent and pending, close by Esc/X/outside, arrows with both ends, hand-over
- [ ] Desktop: Picture in scene, Fill::Picture, shader binding 2, gpu/picture.rs, raster support
- [ ] Desktop: viewer worker (file then bytes, Lanczos3, never upscale), paint quad, pacing, refresh wiring
- [ ] Desktop tests: fit math, decode fallback, raster picture, shell click-open-arrow-close
- [ ] Update docs/attachments.md, docs/design-system.md decisions, add changelog.d fragment
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check; git_ship through the merge queue

<!-- end of generated header: edit below -->

## Why images look bad today

Clicking an image, in a sent message or in the ATTACHED strip while composing, calls `App::open_image` (`aura-ui-terminal/src/app/images/mod.rs`, `host_chat.rs::open_attachment`). That opens `DetailView::Image` over the chat panel. Its `ImagePreview` (`aura-ui-widgets/src/components/image_preview/mod.rs`) shrinks the picture to `KEEP_SIDE` = 480 px and draws it as half-block or octant **text cells**. The desktop has no viewer of its own: it paints those cells. So the blur comes from the viewer, not from storage.

The bytes themselves are kept at full quality. The upload store holds the original at `<data dir>/uploads/<upload id>/<name>` (`aura_exec_tools::uploads::UploadStore`), and the agent's copy goes to `.aura/uploads/...`. The chat's `AttachmentView.preview` holds the original bytes for a message just sent. A chat rebuilt from the record reads back up to 8 whole originals within 16 MiB (`aura-app/src/event_loop/uploads/reload.rs`). Older images get no thumbnail at all.

## Phase 0: Branch and main

- Start the branch (`git_start_task`, unless the current `aura/full-quality-image-viewer-modal-with-arr-rus386` is already this task's fresh branch off main) and merge the latest `origin/main`.
- Check whether the shared `Modal` (`aura-ui-widgets/src/components/modal/mod.rs`) already has the border close button COO2 mentioned. If it does, the viewer uses it. If not, add it to `Modal` as an opt-in: `Modal::close(hovered)` draws a small `Button` with `Icon::Close` at the right end of the top border, and `ModalArea` gains `close: Option<Rect>`. The existing dialogs are left as they are.

## Phase 1: Two versions of every image in the upload store

- In `aura-exec-tools/src/uploads`, add thumbnail storage with no image dependency: `UploadStore::put_thumbnail(reference, png)`, `local_thumbnail(reference)` and the path `<root>/<upload id>/.<name>.thumb.png`. A name that starts with a dot is never one `sanitize_file_name` returns, so it can't collide with an attachment, and it never goes to a workspace. Split `write::confined` so the existing checks (a real folder right under the root, temp file then rename) also cover this name.
- In `aura-app/src/event_loop/uploads/thumbnail.rs` (new), add `image` (already a workspace dependency; the binaries that use aura-app already link it). `encode_thumbnail(data)` decodes under limits (16384 px a side) and shrinks to fit 512 px with `DynamicImage::thumbnail`, never enlarging. It encodes PNG so transparency is kept. `stage_in` writes a thumbnail for each image after `stage_all`, on the blocking pool under a timeout. A failed thumbnail is a `warn!` and the message still sends. The original stays the full-quality copy, and the agent's workspace gets the original only.
- `reload.rs`: a rebuilt chat's `preview` becomes the thumbnail when there is one. When there isn't (images sent before this change), it falls back to the original as today. Thumbnails count against `MAX_PREVIEW_BYTES` but not `MAX_PREVIEWS`, so more history shows thumbnails. `local_path` still points at the original, which the viewer reads. Run `cargo hakari generate && cargo hakari manage-deps` after adding the dependency (install cargo-hakari if it is missing).

## Phase 2: One viewer modal in the App

The viewer is the App's, so the terminal and the desktop share its keys, clicks and gallery. It replaces `DetailView::Image`.

- **Gallery** (new `app/images/viewer.rs`, with view types in `view/chat/viewer.rs`). A `GalleryImage` has an id, name, media type, size and an `ImageSource { path: Option<PathBuf>, bytes: Option<Arc<[u8]>> }`. The best quality is read first: the app's original, then the bytes in memory. The gallery lists the images of the conversation on screen (`self.messages`, `AttachmentView`s of kind Image that have a source), in message order and then attachment order. The images waiting in the input follow, in chip order. It is snapshotted when it opens, starting at the clicked image.
- **Ends: stop, no wrap.** Left on the first image and Right on the last do nothing, and that end's on-screen arrow shows disabled. Wrapping would jump from the newest image to the oldest without a cue.
- Add `Dialog::Image`, `AppState::ShowingImage` and the gallery in `ModalLayer`, plus the arms in `modal_key`, `close_dialog`, `modal_mouse`, `wheel_picker` and `Dialog::ALL`.
  - Keys: Left/Right step, Home/End jump, Esc and `q` close, `o` opens the system viewer (the temp-copy logic moves to a free function in `image_preview/view.rs`).
  - Clicks: outside the box closes it (the existing modal rule), the X closes, ‹ and › step. Moving the pointer lights the buttons.
- `open_image_at` (grid clicks on chat and pending thumbnails) and `open_attachment` (desktop `ChatAction::OpenAttachment`) open the gallery at that image. An image card with only a local copy opens the viewer too. A file is still only shown in its folder.
- Remove `DetailView::Image`, `image_view_mut`, the detail renderer's `draw_image` and `image_header`, the `Image` key branch in `handle_detail_key` and `detail_image_rect`.

## Phase 3: Drawing the modal

`renderer/modals/image.rs` (new), called from `render_modal_layer`, draws a `Modal` as wide and as tall as the screen allows: blank body lines up to `body_room`, so it fills the modal view and is centered.

```text
┌ shot.png ────────────────────────────── 3 of 12 ─ ✕ ┐
│                                                      │
│              (image, fitted and centered)            │
│                                                      │
└─────────────── ‹   PNG · 1.20 MiB   › ───────────────┘
```

- The title is the image's stored name, with its case kept as paths are. The top border carries `n of N` and the close button.
- ‹ and › are lone-`Mark` small `Button`s on the bottom border, around the type and size, so the desktop lights them as icon squares. They are glyphs because the icons have no left chevron (as decided for the vault). They are left out when there is one image.
- **Terminal:** draw the current image's `ImageView` lines, decoded lazily (a file source is read bounded), centered in the body. `visible_image_placements` returns only the viewer's placement (`PlacementSlot::Detail`) while this modal is on top, so Kitty terminals show it sharp and nothing shows through the backdrop.
- **Desktop hand-over:** with the chat hosted, the App decodes nothing. It publishes `App::hosted_image() -> Option<&HostedImage>` (body cells, the `GalleryImage`, position), which is set each frame the modal is drawn and cleared otherwise (an approval on top hides it).
- Help text: add the viewer's keys.

## Phase 4: Desktop paints the original sharp

The atlas is 1024 px wide and shared with glyphs, so a full-size image can't live in it. The desktop gets one dedicated picture texture instead.

- `scene.rs`: add `Picture { id, width, height, rgba: Arc<[u8]> }` (Debug and Eq by id and size, not pixels), `Scene.picture: Option<Arc<Picture>>` and `Fill::Picture`, whose `u, v` index the picture.
- `quad.wgsl`: add binding 2 for the picture texture, and fill kind 3 reads it texel for pixel.
- `gpu/picture.rs` (new): the `Renderer` uploads a picture whose id changed, keeps a 1×1 blank otherwise, and rebuilds the bind group when the atlas or the picture texture changes.
- `raster.rs`: `paint_texels` takes its source as pixels plus size, so `Fill::Picture` reads `scene.picture` and the CPU and GPU match.
- `viewer/` (new, beside `chat/thumbs.rs`): `ImageViewer` with a worker thread. It reads the source (file first, then bytes; bounded), decodes once and keeps the last decoded image for resizes. It fits the image to the body's physical pixels with Lanczos3, **never upscaling**: a smaller image is shown 1:1, centered. Each frame, `paint` turns the body cells into a pixel rect, asks for the picture at that size, and emits one `Fill::Picture` quad into the top layer. Until it arrives it draws the image placeholder icon, and in the error color if the image can't be read. It reports `waiting()`.
- Wiring: `View.viewer` comes from `tui.hosted_image()` in `shell/refresh.rs`. `Painter` sets `scene.picture`. `shell/pacing.rs` keeps frames coming while the viewer waits, as for thumbnails. `paint/mod.rs` is at 498 lines, so move a small piece out (for example `rebase` and `Basis`) to stay under 500.

## Tests

- **Storage:** exec-tools tests that `put_thumbnail` writes the hidden name next to the original, refuses a symlinked upload folder, and is found by `local_thumbnail`. aura-app tests that `stage_in` keeps the original byte for byte, adds a PNG thumbnail no larger than 512 px and never enlarges a small image. Bytes that are not an image get no thumbnail and the message still stages. In `reload`, a thumbnail is preferred, the original is the fallback for old uploads, and `local_path` is the original.
- **App:** opening from a sent message and from a pending thumbnail, in gallery order across messages and the input. Esc, `q`, X and a press outside close it. Left and Right step and stop at both ends, Home and End jump. `hosted_image` is handed over only while it is on top and hosted. The Kitty placement shows only while it is on top. The `wheel_every_list` and modal tests are updated for the new dialog. `host_chat/tests.rs` covers `OpenAttachment` opening the modal.
- **Widgets:** `Modal::close` places its cell on the top border (if added here).
- **Desktop:**
  - The fit math never upscales.
  - The decoder prefers the file and falls back to the bytes.
  - `raster` paints `Fill::Picture` from the scene's picture, and a GPU-vs-raster case runs where an adapter exists.
  - A shell test clicks a native chat image and gets the modal. The scene has a picture as large as the body allows for a big image, or 1:1 for a small one. Right then Esc are covered. `pointer/tests/native_chat.rs` is updated where it expected `detail_view()`.
- **Checks**, from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for aura-exec-tools, aura-app, aura-ui-widgets, aura-ui-terminal and aura-desktop, `bash scripts/check_file_size.sh`, and hakari.

## Docs and shipping

- `docs/attachments.md`: the thumbnail beside the original, what reads which, and that old uploads fall back.
- `docs/design-system.md`: a Components entry for the image viewer, and Decisions entries:
  - It is a modal, not a panel view.
  - It fills the modal's room and is centered.
  - It never upscales.
  - It stops at the ends.
  - The arrows are ‹ › glyphs on the bottom border.
  - The gallery covers the chat's images in order and then the input's.
  - The terminal shows half-blocks and Kitty with the same keys.
- Add `changelog.d/full-quality-image-viewer-modal-with-arr-rus386.md` in the `### title` / `##### Added|Changed` format.
- `git_ship`, merging main again if the queue reports conflicts. The chat-area work by RUS384, RUS385 and RUS382 may touch `host_chat.rs` and the chat painter, so changes there stay minimal.

## Risks

- **Desktop shader and bind-group change.** It affects every frame, so the blank 1×1 picture keeps the bind group valid with no viewer open, and the GPU tests guard it.
- **Thumbnail work delays staging.** It runs on the blocking pool under a timeout, and failures never block a message.
- **Snapshotted gallery.** Images arriving while it is open are not added until it is opened again. This is recorded as a decision.
