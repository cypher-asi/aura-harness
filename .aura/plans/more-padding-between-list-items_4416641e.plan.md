---
name: More padding between list items
overview: 'Give every list more room between items through the one shared list pitch. On the desktop each list item grows by a single constant, half a grid row: single-line rows go from 1.3 to 1.5 rows, and two-line items (channel MEMBERS, HISTORY, BENCH) to 2.5. The terminal keeps whole-cell rows unchanged. Shipped as a small PR of its own, separate from the channel reorder.'
todos:
- id: coord
  content: 'Message FEN6 about Body::items and split_pinned_items; confirm #163 reads recorded rows areas'
  status: pending
- id: pitch
  content: ListPitch {cell, gap}, tall(item_rows), fit by items, list_items, ListBand item_rows/tall; tests
  status: pending
- id: panels
  content: Channel MEMBERS, HISTORY, BENCH through list_items(2); INTEGRATIONS check; QUEUE left on grid
  status: pending
- id: desktop
  content: 'Desktop: LIST_ITEM_GAP_EM=0.5, per-band tall in painting and cell_in_bands; paint and pointer tests'
  status: pending
- id: panel-tests
  content: Per-panel band tests and the terminal-unchanged test
  status: pending
- id: ship
  content: STYLEGUIDE, changelog, fmt/clippy/size/tests, push, PR into the queue, report
  status: pending
---

# More padding between list items

Give every list more room between items through the one shared list pitch. On the desktop each list item grows by a single constant, half a grid row: single-line rows go from 1.3 to 1.5 rows, and two-line items (channel MEMBERS, HISTORY, BENCH) to 2.5. The terminal keeps whole-cell rows unchanged. Shipped as a small PR of its own, separate from the channel reorder.

## Todos

- [ ] Message FEN6 about Body::items and split_pinned_items; confirm #163 reads recorded rows areas
- [ ] ListPitch {cell, gap}, tall(item_rows), fit by items, list_items, ListBand item_rows/tall; tests
- [ ] Channel MEMBERS, HISTORY, BENCH through list_items(2); INTEGRATIONS check; QUEUE left on grid
- [ ] Desktop: LIST_ITEM_GAP_EM=0.5, per-band tall in painting and cell_in_bands; paint and pointer tests
- [ ] Per-panel band tests and the terminal-unchanged test
- [ ] STYLEGUIDE, changelog, fmt/clippy/size/tests, push, PR into the queue, report

<!-- end of generated header: edit below -->

## How it works today

The desktop sets a `ListPitch { cell, tall }`: an 18 px cell and 23 px list rows, from `theme::LIST_ROW_EM = 1.3` in `aura-desktop/src/theme.rs`. Lists that call `App::list_rows` get fewer rows and record a `ListBand`, which `paint/bands.rs` paints `tall` pixels a row and maps the pointer back through (`cell_in_bands`). The panels split three ways:

- **Through `list_rows`, one line an item:** CHANNELS, PROJECTS, AGENTS, ARCHIVE (via `split_pinned`), Kernel MEMBERS, PROCESSES, the side lists (`Body::list`), and INTEGRATIONS.
- **Through `list_rows`, two lines an item:** BENCH, whose two lines are each stretched to 1.3, which is why it reads looser than MEMBERS.
- **Not through `list_rows`:** a channel's MEMBERS and HISTORY (two-line, `Body::new`), and QUEUE, which is a document of sections.

## One constant, per item

The setting becomes extra height per **item**, not per row. In `aura-desktop/src/theme.rs`, `LIST_ITEM_GAP_EM = 0.5` replaces `LIST_ROW_EM`: half a grid row more for every list item. That gives:

| Item | Today | New |
|---|---|---|
| Single-line row | 1.3 rows (23 px at 14 pt) | 1.5 rows (27 px) |
| Two-line item | 2 rows (MEMBERS, HISTORY) or 2.6 (BENCH) | 2.5 rows (45 px), each line 1.25 |

So two-line items get the same half-row gap as everything else, and BENCH now matches MEMBERS exactly. Text stays vertically centred, because each line is still painted as one stretched cell, as today. Tuning later is a one-line change to the constant.

- **`aura-ui-terminal/src/app/list_bands.rs`:**
  - `ListPitch` becomes `{ cell, gap }`, the extra pixels per item, with `tall(item_rows)`, the pixel height of one line of an item of `item_rows` lines: `cell + gap / item_rows`, rounded.
  - `fit(rows, item_rows)` returns whole items' worth of rows, so a two-line list never ends on half an item.
  - `App::list_rows(panel, rows)` stays for single-line lists. The new `App::list_items(panel, rows, item_rows)` records the band with its `item_rows`.
  - `ListBand` gains `item_rows` and `tall`, so the desktop paints and hit-tests each band at its own pitch.
  - The default pitch, `gap = 0`, still returns the area unchanged, so the terminal is untouched.
- **Two-line panels:** these go through `list_items(.., 2)`:
  - a channel's MEMBERS and HISTORY, via a new `Body::items(app, panel, rows, n, focused)`;
  - BENCH, via `split_pinned_items`, with "+ New bench" still pinned on one plain row.

  Their visible-item counts, scroll and row lookups already divide by their row counts (`CHANNEL_MEMBER_ROWS`, `HISTORY_ROWS`, `BENCH_ROWS`). They now get the shrunk area, so nothing else in them changes.
- **INTEGRATIONS:** already single-line rows through `list_rows`, with a blank row between entries, so it gets 1.5× through the shared code.
- **QUEUE:** stays on grid rows. It is a document whose entries are already sections with a blank row between them. A taller pitch would stretch prose and fact lines, and hovering a time or branch maps lines one to one. The report says so.
- **`aura-desktop`:**
  - `Metrics::list_pitch()` sends `gap = round(cell * LIST_ITEM_GAP_EM)`, and `paint/bands.rs` and `cell_in_bands` use each band's `tall`, not one global row height.
  - Menus and notices drawn over a band stay unstretched, as today, because the covered-span logic is unchanged.

## Terminal: no change

Rows are whole cells. The cheapest padding would be a blank spacer row under each two-line item, which costs a third of what MEMBERS, HISTORY and BENCH show: 200 members would show 6 per 20 rows instead of 10. A spacer under every single-line row would halve the lists. It would also move every row lookup, the keyboard's page sizes and the drag auto-scroll geometry FEN6 and my channel reorder rely on, in panels that are already tight in an 80×24 terminal. So the terminal keeps one cell per row, and the padding is a desktop thing. STYLEGUIDE.md says why, next to the constant.

## Geometry others rely on

Hit-testing stays in the terminal UI's own cells: lists record the shrunk area after `list_items`, and the desktop maps pixels back to those cells. So clicks, hover, FEN6's drag auto-scroll in #163, which reads recorded rows areas, and my channel reorder all land on the same rows as before. Before editing I'll message FEN6 that `Body::new` → `Body::items` changes for channel MEMBERS and HISTORY, and that `split_pinned` gains a sibling.

## Tests

- **`app/list_bands/tests.rs`:**
  - `tall(1)` and `tall(2)` at the desktop pitch: 27 and 22 px at an 18 px cell.
  - `fit` keeps whole two-line items.
  - The default pitch records nothing.
  - Each listed panel records its band at the new height, with `item_rows`: CHANNELS, PROJECTS, AGENTS, ARCHIVE, channel MEMBERS, BENCH, HISTORY and INTEGRATIONS are each drawn and their band checked.
  - QUEUE records no band.
- **The terminal choice:** a test draws channel MEMBERS, HISTORY and BENCH at the default pitch and checks that items still sit two rows apart with no spacer.
- **`aura-desktop` `paint/bands/tests.rs` and `shell/pointer` tests:**
  - A single-line band paints a row at 27 px, and a two-line band at 22 px per line.
  - `cell_in_bands` maps a pixel on either line of the second item to that item's rows.
  - A pointer click on the third CHANNELS row, and on the second line of a two-line MEMBERS item, opens the right one.
  - A drag in a band lands on the right row.

## Docs and shipping

- STYLEGUIDE.md: the list-spacing paragraph now names `LIST_ITEM_GAP_EM`, the 1.5 and 2.5 figures, QUEUE's exception and the terminal's reasons.
- The fragment is `changelog.d/list-item-padding-rus206.md`.
- Before shipping: fmt, clippy on the touched files, the file-size check, and tests for aura-ui-terminal, aura-ui-widgets and aura-desktop.
- This is a small PR of its own, based on main. This machine pushes only `aura/channels-ui-polish-batch-rus206`, so the PR comes from that branch, as before. It is queued, not merged by hand.
- I'll tell COO2 the choice for each surface, the PR link and the merge commit.
