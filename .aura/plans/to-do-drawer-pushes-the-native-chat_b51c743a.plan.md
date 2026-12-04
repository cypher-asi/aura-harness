---
name: To-do drawer pushes the native chat
overview: When the to-do drawer under the chat opens or closes on the desktop, the native chat's bottom edge rides on the drawer's top border. The messages move with it, frame by frame, on the same fold motion. A chat pinned to the bottom keeps its newest message right above the drawer the whole way.
created_at: 2026-12-04T18:52:15Z
author: 9c2294d33a108d0f18bb618ba814639de0d135f52d08c0b55e4f85d6ed9f37d6
model: claude/claude-opus-5-5
machine: aura-rus382-9c22
todos:
- id: fold-edge
  content: Add FoldMotion to paint::Fold and row_shift() in paint/fold.rs, with fold_tests
  status: pending
- id: scroll-reach
  content: Add above/below reach to chat Scroll and place(), with scroll tests
  status: pending
- id: chat-ride
  content: ChatCanvas.edge + ChatPainter ride (chat/paint/ride.rs), split marks.rs out of chat/paint.rs
  status: pending
- id: painter-wire
  content: 'Painter: set edge in lay_out (paint/chat_edge.rs), append riding layers after fold::apply; move text_slide helpers out'
  status: pending
- id: shell-tests
  content: 'Add shell/pointer/tests/drawer_push.rs: pinned open/close lockstep, scrolled-up no jump and never over the drawer'
  status: pending
- id: docs
  content: Update COLLAPSIBLES.md and module docs; add changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy, aura-desktop tests, file size check; pull main, reconcile with RUS378, git_ship
  status: pending
---

# To-do drawer pushes the native chat

When the to-do drawer under the chat opens or closes on the desktop, the native chat's bottom edge rides on the drawer's top border. The messages move with it, frame by frame, on the same fold motion. A chat pinned to the bottom keeps its newest message right above the drawer the whole way.

## Todos

- [ ] Add FoldMotion to paint::Fold and row_shift() in paint/fold.rs, with fold_tests
- [ ] Add above/below reach to chat Scroll and place(), with scroll tests
- [ ] ChatCanvas.edge + ChatPainter ride (chat/paint/ride.rs), split marks.rs out of chat/paint.rs
- [ ] Painter: set edge in lay_out (paint/chat_edge.rs), append riding layers after fold::apply; move text_slide helpers out
- [ ] Add shell/pointer/tests/drawer_push.rs: pinned open/close lockstep, scrolled-up no jump and never over the drawer
- [ ] Update COLLAPSIBLES.md and module docs; add changelog.d entry
- [ ] fmt, clippy, aura-desktop tests, file size check; pull main, reconcile with RUS378, git_ship

<!-- end of generated header: edit below -->

## How it works today

When you click a drawer's control (fold `—`/`+`, `+N more`, `less`, maximize), the desktop starts the one fold motion (`aura_ui::design::FoldMotion`, 150 ms, cubic ease-out). `Shell::turn_chevrons` builds a `ListFold` (`shell/pointer/fold/mod.rs`). It covers the chat column's rows, from under the chat's title bar down to the input box, and pairs them with the frame before the click by what each row says. Each frame, `paint::fold::apply` (`paint/fold.rs`) then moves every quad on those rows from where it was to where it is now.

The native chat doesn't fit that model. Its body rows are blank in the grid, because `ChatPainter` (`chat/paint.rs`) paints the conversation itself. It lays the conversation out against the new, already shorter or taller body: `place` in `chat/scroll/mod.rs` follows the end, or works from the App's anchor. It also clips to the new body's cells. The blank body rows pair with themselves, so they never move. So at the click a pinned chat jumps straight to its final place, and the drawer slides over a strip that is blank or cut off. A chat scrolled up gets its bottom covered or revealed. Nothing moves with the drawer.

The App already scrolls the chat from the bottom (`App::sync_chat_scroll`: the first row is `total - height - offset`). So once the fold is over, the content under the drawer is already in the right place. Only the frames in between are wrong.

## The change: the chat's bottom edge rides on the drawer's border

The row right under the chat body (`HostedChat::body.bottom()`) is the drawer's top border. The fold pairs that row and moves it. While a fold runs, the chat paints as if its body ended where that border is drawn this frame. The conversation moves from where it was painted before the click to where it is now, eased the same way.

- **The edge.** A new `pub(crate) fn row_shift(view, fold, at: Position) -> Option<i32>` in `paint/fold.rs` returns how many pixels lower than this frame puts it the fold draws grid row `at.y`. It reuses `Lines`, `Before`, `pairs` and `Shifts::of`, so the result matches the border's own stroke exactly. It returns `None` when the row is outside the fold's rows or columns, or isn't one both frames have. `paint::Fold` gets a `motion: FoldMotion` field (filled by `ListFold::view` from `Turning::list`), so the chat can tell one fold from the next.
- **The canvas.** `ChatCanvas` gets `edge: Option<BodyEdge>`, where `BodyEdge { motion: FoldMotion, by: i32, ahead: f32 }`. `by` is the border's shift this frame and `ahead` is `1 - fold.at`. `chat_of` in `shell/refresh.rs` leaves it `None`. `Painter::lay_out` fills it from `view.fold` with `row_shift` at `(body.x, body.bottom())` before painting the chat. A small helper in a new `paint/chat_edge.rs` does this.
- **The move.** On the first frame of a fold (a `motion` the painter hasn't seen), `ChatPainter` works out how far to move the content (call it Δ). It compares where the last frame painted a block (its `shown` list, still the pre-click frame) with where the plain placement puts that block now, using the last block both lists have. If no block is shared, Δ is `by / ahead` while following and 0 otherwise. Each frame the blocks are drawn `round(Δ * ahead)` lower than their placement, with the same easing as the border. For a pinned chat, Δ equals the border's own move, so the newest message stays the same distance above the drawer on every frame.
- **Filling the gap.** `Scroll` (`chat/scroll/mod.rs`) gets `above` and `below` reach in pixels. `place` takes in the blocks above the anchor or the first block placed, and below the bottom, that the shifted window shows. This doesn't move any block it would place anyway. The window runs from the rims' top to `rims.bottom + by`. The clip is the body cells and the rims, plus a strip over the body's columns down to the moved edge while the drawer is still lower, all cut off at that edge. `body()` and the pointer's `open` areas follow it.
- **Paint order.** While the edge is set, the conversation is cut into the painter's own `riding` layers instead of `out`, so `fold::apply` doesn't move it a second time. `Painter::paint_with` adds those quads after `fold::apply`. The rows going out of the frame before the click are drawn last by the fold, and they would otherwise cover the chat. The chat is clipped above the border, so nothing it now covers belongs to the drawer. The input's text still goes through `out` as today.

```mermaid
flowchart LR
  A[click on drawer control] --> B[ListFold + FoldMotion]
  B --> C[row_shift of row under chat body]
  C --> D[ChatCanvas.edge]
  D --> E[ChatPainter: place, shift by Δ·ahead, clip at moved edge]
  E --> F[riding layers appended after fold::apply]
```

## Scroll behaviour

- **Pinned to the bottom.** The newest message rides on the drawer both ways and ends on the body's bottom. The view stays `following`.
- **Scrolled up.** The content moves by what the App's bottom-anchored scroll moved it, from exactly what was on screen to where it rests. It can't jump at the click or at the end. It is always clipped above the border, so it never draws over the drawer.
- **Held message or short conversation.** A message just sent and held at the top, or a conversation shorter than the body, stays still because the App keeps it still (Δ is 0). The drawer covers or reveals only the blank below it.

The rule depends only on the row under the chat body moving. The QUEUE panel's folds and maximize/restore get the same behaviour, and folds in other panels are untouched (`row_shift` returns `None`).

## Keeping files in bounds

`chat/paint.rs` (499 lines) and `paint/mod.rs` (498) are at the 500-line limit.

- `ChatPainter::flash`, `light` and `underline` move to `chat/paint/marks.rs`.
- The new move logic goes in `chat/paint/ride.rs`.
- `text_slide` and `blank_span` move from `paint/mod.rs` to `paint/text_slide.rs`.
- Long functions are split into named steps (`paint_view` especially) to stay under clippy's 50 lines.

RUS378's branch (`aura/chat-terminal-switch-transition-2-rus378`) also edits `paint/fold.rs`, `paint/mod.rs`, `shell/refresh.rs` and `shell/pointer/tests/mod.rs`. To keep conflicts small, the edits to those files are limited to a few lines. Before shipping, pull main and keep both behaviours: the input slide wrapping `painter.paint`, and the riding chat.

## Tests

- In `paint/fold_tests.rs`: `row_shift` gives a paired row the shift its quads get from `apply`, at 0, part way and 1, and `None` outside the rows or columns or for an unpaired row. `fold_of` gains the motion.
- In `chat/scroll/tests.rs`: with `above`, blocks above the anchor and above a following chat's first block are placed, and with `below`, blocks past the bottom are placed. Blocks placed without reach keep their tops.
- A new `shell/pointer/tests/drawer_push.rs` on the real painter, with 40 notes and to-dos as in `native_edges.rs`, sampling before the click, as it lands, at FOLD/3 and 2·FOLD/3, and after:
  - A pinned chat as the drawer opens. The distance from the newest block's bottom (`painter.chat().bottom_of`) to the drawer header's painted glyph top stays within 1 px on every sample. Nothing jumps as the click lands. The middle sample sits strictly between before and after. Afterwards the view is still `following`, and the newest block ends on the body's bottom.
  - The same for a pinned chat as the drawer closes.
  - A chat scrolled up (`scroll_up(12)`) as the drawer opens and closes. A block on screen before the click is where it was as the click lands. On every sample, `covers` is false a pixel under the drawer's stroke, and the chat's bottom isn't below the drawer's header.
- The existing `fold_motion.rs` drawer tests and `native_edges.rs` must still pass. `header_button` in `fold_motion.rs` becomes `pub(super)` for reuse.

## Docs and changelog

- `crates/ui/aura-ui-terminal/COLLAPSIBLES.md` and the module docs of `chat/paint.rs` and `paint/fold.rs` say that the native chat's bottom edge rides on a drawer's fold.
- The changelog entry goes in `repos/aura-harness/changelog.d/to-do-drawer-pushes-chat-content-rus382.md`.

## What could go wrong

- If the border row under the body isn't paired by `align` in some layout (for example when a maximized drawer hid the chat's bar), `row_shift` returns `None` and the chat behaves as today. The drawer tests show whether open, close, `+N more` and `less` all pair it.
- `lay_out` can run twice in one frame when the atlas resets. Δ is stored with the fold's motion, so the second run keeps it rather than measuring against the already-moved frame.

## Checks

From `repos/aura-harness`:
- `cargo fmt --all`
- `cargo clippy -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
