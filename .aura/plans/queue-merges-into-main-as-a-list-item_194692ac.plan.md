---
name: 'QUEUE: Merges into main as a list item'
overview: Remove the repo folder and cloud-runner sentence under QUEUE's merges-into heading, and draw "Merges into main" as a one-row ListItem in its own band at the list pitch, so it gets the desktop's list item height, face, inset and icon column.
created_at: 2026-12-04T06:41:33Z
author: 51b4d6eda8504aa427578f314bdb14da356a23fafd28363ba53706da99a17065
model: claude/claude-opus-5-5
machine: aura-rus341-51b4
todos:
- id: rows-for
  content: Add ListPitch::rows_for and App::list_span in app/list_bands.rs with a table test
  status: pending
- id: target-module
  content: 'Add channel_queue/target.rs: target_item and draw_target via Body::list + draw_list'
  status: pending
- id: wire-layout
  content: Call draw_target in render_list and the empty-queue branch; drop target_section (repo, runner lines)
  status: pending
- id: docs
  content: Update mod.rs/buttons.rs doc diagrams, STYLEGUIDE.md QUEUE paragraph, changelog.d entry
  status: pending
- id: tests
  content: Update channel_queue, list_padding, side_panel_design, links tests; add alignment test
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal tests, aura-desktop panel_rest tests, file size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# QUEUE: Merges into main as a list item

Remove the repo folder and cloud-runner sentence under QUEUE's merges-into heading, and draw "Merges into main" as a one-row ListItem in its own band at the list pitch, so it gets the desktop's list item height, face, inset and icon column.

## Todos

- [ ] Add ListPitch::rows_for and App::list_span in app/list_bands.rs with a table test
- [ ] Add channel_queue/target.rs: target_item and draw_target via Body::list + draw_list
- [ ] Call draw_target in render_list and the empty-queue branch; drop target_section (repo, runner lines)
- [ ] Update mod.rs/buttons.rs doc diagrams, STYLEGUIDE.md QUEUE paragraph, changelog.d entry
- [ ] Update channel_queue, list_padding, side_panel_design, links tests; add alignment test
- [ ] Run fmt, clippy, aura-ui-terminal tests, aura-desktop panel_rest tests, file size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The QUEUE tab of a channel's side panel (`crates/ui/aura-ui-terminal/src/renderer/channel_queue/`) draws the lines above the day list as one info document (`head_doc` in `mod.rs`). Its first part, `target_section`, writes a `MERGES INTO  main` section heading, then the repo's folder (`queue.repo`), then the cloud runner's one-sentence status (`queue.runner`, for example "Merges are tested and land on the cloud runner …"), then `BROKEN` when the target fails. The hold and history buttons come after it. A document is a flat band, so on the desktop every one of its rows stays one grid row tall (18 px) in the document face. List items go through `App::list_items` / `App::list_rows`, and the desktop paints them taller (27 px for a one-line item at its 18/9 pitch), in the content face, with `ROW_INSET` and the shared icon column. So the heading looks like a one-off label next to the day headings and entries.

The empty queue (`empty_doc`, drawn through `draw_doc`) shows the same `target_section` above its "No merges yet" note.

## What changes

**The text goes.** `target_section` loses the repo folder line and the runner sentence. That leaves only `broken_section`, so `head_doc` and `empty_doc` call `broken_section` directly and `target_section` is deleted. The runner's status still shows on its MEMBERS row and the HOST tab. The view field stays, so no protocol change. `BROKEN`, `Held by …`, `Hold the queue`, `History cleared …` and `Clear the history` all stay where they are. They are state and actions, not description, and RUS330 is reworking QUEUE's buttons into icon buttons, so I leave them alone. I asked RUS330 where those buttons are going. If they move onto this row, the item already has `ListItem::buttons` and `end` free for them.

**The heading becomes a list item.** A new module `channel_queue/target.rs` draws the row:

- `target_item(target, theme) -> ListItem` builds `ListItem::new(CellState::of(false, false), StatusIcon::new("", muted), format!("Merges into {target}"))`. It is the same shared item every list uses, so it gets the list's first-tier face and color, `ROW_INSET`, and its name in the icon column's text column, lined up with the entries' titles and the day labels. Whatever list item height and font RUS333 sets reaches it unchanged.
- `draw_target(frame, (area, inner), app, theme, queue) -> Rect` returns `inner` untouched when the target is unknown. Otherwise it takes the top `app.list_span(1, 1)` rows of `inner` and draws a one-row `ListView` there through `Body::list(...).draw_list(...)`. That records a list band at the list pitch and hands the desktop a `PaneView` for the QUEUE tab. It returns the rows left under it.
- `render_list` (`list.rs`) calls it first, right after `in_flight::draw`, and lays the head document and the day list out in the rows left. The empty-queue branch of `render_channel_queue` (`mod.rs`) calls it before `draw_doc`, so both states start with the same row.

**A band that never runs into the row under it.** The desktop stretches a band's drawn rows over its whole grid rows and doesn't shift the rows under it. So a lone item needs the fewest whole grid rows that hold its pixels. `ListPitch::rows_for(items, item_rows)` in `app/list_bands.rs` returns that: with no gap it is `items * item_rows`, otherwise `ceil(items * item_rows * tall(item_rows) / cell)`. `App::list_span` exposes it for the current pitch. In a terminal that is 1 row, exactly as before. At the desktop's 18/9 pitch it is 2 grid rows (`fit(2, 1)` = 1 shown), so the item never overlaps the row under it. **Known limit:** one item alone in a band fills its two grid rows, 36 px against the 27 px nominal, because bands share whole grid rows. Getting exactly 27 px would mean changing how the desktop lays bands out, which is outside this narrow change. I'll say so in the report.

## Docs

- Update the module doc diagrams in `channel_queue/mod.rs` and `channel_queue/buttons.rs` (no `MERGES INTO` heading, no folder line).
- Update the QUEUE paragraph of `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 742).
- Add `repos/aura-harness/changelog.d/queue-view-merges-into-main-as-a-list-it-rus341.md`.

## Tests

Renderer tests live under `src/renderer/tests/`:

- `channel_queue.rs`: the header assertions move from `MERGES INTO  main` to `Merges into main`. The `/src/zode` line under it is gone. The runner test becomes one asserting that neither the runner sentence nor the repo folder shows. The bold/colors test starts from the new row. The empty-queue tests look for `Merges into trunk` / `Merges into main`.
- A new test checks that the `Merges into main` name starts in the same column as an entry's title, and that in a terminal the row right under it is the first head line (`Hold the queue`). If `channel_queue.rs` would pass 500 lines, it goes in a new `channel_queue_head.rs` registered in the tests `mod.rs`.
- `list_padding.rs`: `band_over("Merges into")` becomes `Some(ONE_LINE)`, a single-line list band and no longer the document's cell height.
- `side_panel_design.rs`: drop the button-vs-repo-folder column check (the folder is gone) and keep the no-blank-rows ordering. Hold, clear and the first day stay consecutive.
- `channel_queue_links.rs`: a click on `Merges into` opens nothing.
- `app/list_bands/tests.rs`: a table test for `ListPitch::rows_for`. Default pitch: n rows. Desktop: 1×1 → 2, 2×1 → 3, 1×4 → 5. Each result `fit`s back to the whole items.

## Checks

From `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, then `cargo test -p aura-desktop snapshot::panel_rest` (QUEUE paints from its views both ways), plus `bash scripts/check_file_size.sh`. Then ship with `git_ship` from the current task branch. If the queue reports a conflict with RUS330, RUS333, RUS334 or RUS340, pull main, resolve, and ship again.
