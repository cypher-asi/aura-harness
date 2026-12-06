---
name: 'Gallery: no loading flash when stepping images'
overview: In the desktop lightbox, stepping to another image keeps the current picture and its caption on screen until the next one is ready, and the loading icon appears only after 300 ms. A failed image still shows its error state at once. A small cache of recent pictures makes stepping back instant.
created_at: 2026-12-05T20:21:42Z
author: 0d5bd33a624d8c5071c3c6a86547f291d70e22cdef25eb7cc4e31a017614ee41
model: claude/claude-opus-5-5
machine: aura-rus480-0d5b
todos:
- id: branch
  content: git_start_task for the gallery loading-flash fix
  status: pending
- id: cache
  content: 'ImageViewer: keep the last 3 pictures, settle any answer, add the with_worker test constructor (viewer/mod.rs)'
  status: pending
- id: hold
  content: 'Lightbox: add LOADING_DELAY, since/held, the stand_in choice and split paint_lightbox (viewer/lightbox.rs)'
  status: pending
- id: tests
  content: 'Add viewer/stepping_tests.rs: held, slow, quick steps, failed, first open, cache hit'
  status: pending
- id: docs
  content: Update the module docs, docs/design-system.md and the changelog.d entry
  status: pending
- id: gates
  content: Run fmt, clippy -D warnings, the aura-desktop tests and check_file_size.sh, then git_ship
  status: pending
---

# Gallery: no loading flash when stepping images

In the desktop lightbox, stepping to another image keeps the current picture and its caption on screen until the next one is ready, and the loading icon appears only after 300 ms. A failed image still shows its error state at once. A small cache of recent pictures makes stepping back instant.

## Todos

- [ ] git_start_task for the gallery loading-flash fix
- [ ] ImageViewer: keep the last 3 pictures, settle any answer, add the with_worker test constructor (viewer/mod.rs)
- [ ] Lightbox: add LOADING_DELAY, since/held, the stand_in choice and split paint_lightbox (viewer/lightbox.rs)
- [ ] Add viewer/stepping_tests.rs: held, slow, quick steps, failed, first open, cache hit
- [ ] Update the module docs, docs/design-system.md and the changelog.d entry
- [ ] Run fmt, clippy -D warnings, the aura-desktop tests and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop's image viewer is the lightbox in `repos/aura-harness/crates/surface/aura-desktop/src/viewer/`. Each frame, `Painter::lay_out` calls `ImageViewer::paint_lightbox`, which asks `ImageViewer::picture` for the picture of the current `HostedImage` at the room's size. A worker thread makes the picture. Until it arrives, `picture` returns `None` (it only falls back to the same image at another size), and `paint_waiting` draws the image icon in the middle with the new image's caption under it. Every step forward or back therefore flashes the icon and a caption that jumps to the centre, and the user reads this as "loading / no image". A failed read draws the same icon, faint. `ImageViewer` keeps only one picture, so stepping back to an image seen a moment ago decodes it again.

While a picture is pending, `viewer_waiting()` keeps the shell busy and it repaints every 50 ms `TICK`. So a time-based delay needs no new wake-up: the indicator appears at the first frame after the delay.

## What changes in the lightbox

`lightbox.rs` gets a `LOADING_DELAY` of 300 ms and two new fields on `Lightbox`:

- `since: Option<Instant>`: when the image on screen last changed. `show` sets it when the lightbox opens or the image id differs from the one before. `settle` clears it on close.
- `held: Option<(HostedImage, Arc<Picture>)>`: the image and picture painted last. It is set each frame a picture of the current image is painted. It is cleared when the lightbox opens fresh, so a picture from an earlier session never stands in, and when the lightbox finishes closing.

The choice of what to paint becomes one small, pure function, `stand_in`, which returns an enum:

- `Picture(p)`: the current image's picture is ready, including the same image at another size while a resize is being made.
- `Failed`: the worker could not read the image. The faint icon shows at once, with no delay.
- `Loading`: no picture after `LOADING_DELAY`. The muted icon shows with the new caption.
- `Held(image, p)`: within the delay with a picture held. The previous picture and its own caption stay exactly as they were, and `drawn` stays on them, so a press on the image still keeps the viewer open.
- `Nothing`: within the delay on first open. Only the backdrop shows, with no icon or caption.

`paint_lightbox` is split into short helpers to stay under the 50-line limit: `paint_picture` paints the quad and caption and returns the rectangle. `paint_waiting` becomes a free function that takes `failed: bool` instead of reading `self.failed`. Fast steps such as A, B, C need nothing extra. The worker already drops older requests, and `asked` always names the last image picked, so the held picture A stays until C's answer arrives. B is never shown.

## A small picture cache

In `mod.rs`, `ImageViewer.shown` becomes `kept: VecDeque<(u64, (u32, u32), Arc<Picture>)>`, newest first, capped at `KEPT_PICTURES = 3`: the image on screen and the two before it. That is roughly 40 MB at a large window size.

- `settle` keeps every successful answer, including one for an image already skipped past. Only the answer that matches `asked` clears `asked`, and only a failure that matches `asked` sets `failed`.
- `picture` first looks for an exact match by id and size and returns it without asking the worker. It falls back to the same id at another size while the new size is being made.

Preloading the next and previous images is left out. The lightbox only receives the current `HostedImage`, so preloading would need a new App API in `aura-ui-terminal` to expose the neighbours. The hold and the cache already cover what the user sees.

## Tests

Today the worker answers on its own thread, so a test cannot tell whether a picture is "not yet ready". A `#[cfg(test)]` constructor, `ImageViewer::with_worker(Sender<Request>, Receiver<Answer>)`, lets a test hold the request receiver and send answers by hand, with fixed `Instant`s. A new file, `viewer/stepping_tests.rs`, mounted from `mod.rs`, covers these cases:

- A step to an image that is not ready, within the delay, paints the previous picture: the returned picture's id is A's, `drawn` is set, and no icon is drawn. Once the answer comes, the new picture shows.
- A slow load still shows the held picture at `LOADING_DELAY - 1ms`. At `LOADING_DELAY` it shows the loading icon: no picture is returned, `drawn` is `None`, and there are glyph quads.
- Quick steps A, B, C: a late answer for B does not show B. The held A stays until C's answer, and then C shows.
- A failed load (`picture: None`) shows the error state at once, inside the delay.
- A first open with no answer paints only the backdrop (no over-quads) until the delay, then the icon.
- Stepping back to an image in the cache shows it in the first frame, and the worker is sent no request.

Existing tests stay valid: `lightbox_tests.rs`, `tests.rs`, `shell/pointer/tests/image_viewer.rs` and `chat_images.rs` all paint again after `wait_ready`.

## Docs, changelog, gates

- In `docs/design-system.md`, the Image viewer entry gets one sentence: a step keeps the current image until the next is ready, the image icon appears only after 300 ms, and it shows faint at once for an image that can't be read. The module docs in `viewer/mod.rs` and `lightbox.rs` change the same way.
- A changelog entry goes in `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-desktop viewer::` and the image viewer shell tests, then `bash scripts/check_file_size.sh`. Then `git_ship`.
