---
name: Profile and Settings lists on the shared list item components
overview: Replace the hand-drawn rows of the Profile and Settings panels (the left area list and the main page) with the shared ListItem, ListHeading and ListView components that the Channels list uses, drawn through the same Body and list pitch, so row height, font face, padding, icon column and hover/selected states match.
created_at: 2026-12-04T06:41:44Z
author: 726331d310b88bf0693a063cdd6b7644ff73c224a0e27634a3fb501e8064521f
model: claude/claude-opus-5-5
machine: aura-rus343-7263
todos:
- id: branch
  content: git_start_task for the Profile/Settings shared list items
  status: pending
- id: shell-helper
  content: Add draw_list helper and widen titled_panel in renderer/shell/mod.rs (Body::list, ListView, ScrollView, hit rects)
  status: pending
- id: area-list
  content: Rewrite render_area_list as ListItems with CellState
  status: pending
- id: page-map
  content: Rewrite renderer/shell/page.rs as PageRow -> ListRow mapping (ListHeading, ListItem, StatusDot tones), delete one-off drawing
  status: pending
- id: cleanup
  content: Remove RowAction::is_command and update module docs/diagrams
  status: pending
- id: tests
  content: Unit tests in page.rs and renderer/tests/shell_lists.rs (shared-line match, NAME_COLUMN, hit rects, list bands at tall pitch)
  status: pending
- id: verify
  content: cargo fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file size check
  status: pending
- id: ship
  content: Changelog entry in repos/aura-harness/changelog.d and git_ship
  status: pending
---

# Profile and Settings lists on the shared list item components

Replace the hand-drawn rows of the Profile and Settings panels (the left area list and the main page) with the shared ListItem, ListHeading and ListView components that the Channels list uses, drawn through the same Body and list pitch, so row height, font face, padding, icon column and hover/selected states match.

## Todos

- [ ] git_start_task for the Profile/Settings shared list items
- [ ] Add draw_list helper and widen titled_panel in renderer/shell/mod.rs (Body::list, ListView, ScrollView, hit rects)
- [ ] Rewrite render_area_list as ListItems with CellState
- [ ] Rewrite renderer/shell/page.rs as PageRow -> ListRow mapping (ListHeading, ListItem, StatusDot tones), delete one-off drawing
- [ ] Remove RowAction::is_command and update module docs/diagrams
- [ ] Unit tests in page.rs and renderer/tests/shell_lists.rs (shared-line match, NAME_COLUMN, hit rects, list bands at tall pitch)
- [ ] cargo fmt, clippy -D warnings, tests for aura-ui-terminal and aura-desktop, file size check
- [ ] Changelog entry in repos/aura-harness/changelog.d and git_ship

<!-- end of generated header: edit below -->

## How it works today

Profile and Settings are drawn by `crates/ui/aura-ui-terminal/src/renderer/shell/` in `repos/aura-harness`. Both panels paint their own cells instead of using the shared list components:

- `render_area_list` in `renderer/shell/mod.rs` writes each area name with `set_stringn` at `ROW_INSET`, with its own selection/surface/hover fills. The names have no icon column and no content face, so they sit at a different column than Channels names and the desktop shows them in the wrong font.
- `renderer/shell/page.rs` draws the page with its own label and value column layout (`Columns`, `row_styles`, `draw_row`), and draws account commands as Small `Button`s. Only the headings already use `ListHeading`.
- Neither panel asks for its rows through `App::list_rows`. That call cuts a list to the list pitch and records a `ListBand`. Without it the desktop paints these rows one grid cell tall, while Channels rows get the taller pitch. That is the row height difference the user sees.
- Both panels start one blank row below the border. Channels starts right at the border.

Channels (`renderer/agents/channels.rs`) instead builds a `ListView` of `ListRow::Item(ListItem)` and `ListRow::Heading(ListHeading)`. It gets its rows area from `list_rows` and draws it through `Body`. I will move both panels onto that same path and delete the one-off drawing code. I will not touch the shared components themselves (RUS333 owns them), the dock (RUS330), tabs or borders.

## The change

**A shared drawing step in `renderer/shell/mod.rs`.**
- `titled_panel` will return the bordered body area as well as its inner rect, because `Body` needs the panel for the scrollbar and the band columns.
- A new helper, `draw_list`, takes the full `Vec<ListRow>` and the index to keep in view. It does these steps in order:
  - Asks for its rows with `Body::list(app, panel, inner)`, which applies the list pitch and records the band.
  - Scrolls with `follow_selection`.
  - Builds a `ListView { rows, first, total, .. }.with_icons(app.host_icons())`.
  - Draws it with `Body::draw` and a `ScrollView`, so it gets the same scrollbar as other lists.
  - Returns a full-width `Rect` for each row drawn, with that row's index.
- Every row is exactly one line: items have no second row and headings use `HeadingGap::None`. So line k is grid row `rows.y + k`, and the hit rects stay exact. A comment will state this invariant.

**The left area list.** `render_area_list` builds one `ListItem::new(state, blank icon, name)` per area. The state is `CellState::of(area == screen.area, hover == ShellHover::Area(index))`. The picked area stays lit as Selected whichever panel has focus, the same way Channels lights the open channel. The old dim surface fill for "picked but not focused" goes away, because `CellState` has no such state.

**The page.** `page.rs` is rewritten as a pure mapping, `list_rows(rows: &[PageRow], look: &Look) -> Vec<ListRow>`:
- A heading row becomes `ListRow::Heading(ListHeading::plain(label))`.
- Each fact, setting and command becomes a `ListItem`. Its name is the label, and its `detail` is the value when the value isn't empty. The detail is the item's muted second tier, and the shared row cuts it first when the panel is narrow.
- A row is Selected when it can be picked and is the picked row while the page has focus. It is Hovered when it can be picked and is under the pointer. Read-only facts never light up.
- Value tones move into the icon column as the shared `StatusDot`: `Value::Flag` becomes the accent `●` (`StatusDot::Ok`, used for on, signed in and yolo), `Value::Error` becomes the error `●` (`StatusDot::Failed`), and Plain and Quiet get a blank icon. This keeps the meaning that used to come from the value's color, and puts it in the dot column every list lines up.
- Sign in, Sign out and Account details become ordinary items whose whole row takes the click, like Channels' "New channel" row. The Small button drawing is removed.
- `render_page_panel` keeps only the rects of rows that have an action as page spots, so `ShellHover::Row` and clicks keep working unchanged.

**Code removed.** `Columns`, `label_width`, `MIN_LABEL`, `tone_color`, `is_command`, `row_styles`, `draw_heading`, `draw_command`, `draw_row` and the old `render` go from `page.rs`. `RowAction::is_command` in `app/shell/page.rs` goes too, since nothing else uses it. The `ROW_INSET` import and the module docs and diagrams in `renderer/shell/mod.rs`, `renderer/shell/page.rs` and `app/shell/page.rs` (which say "a value at the right", "Small button" and "surface") are updated to describe the shared rows.

## Decisions

- **Values are shown as the item's detail, not right-aligned at the row's end.** The end slot is meant for times and codes, and it isn't cut on narrow rows. The detail is the shared "what is said about it" slot, and it truncates safely.
- **Tone is shown as a StatusDot in the icon column.** `ListItem` has no colored detail, so this is the shared way to keep "on" and "failed" visible without changing the components.
- **No `PaneView` is handed over for these panels.** `PaneTab` has no Profile or Settings tab, and adding one would ripple through panes, the desktop snapshots and RUS342's tab work. The band alone gives the desktop the taller pitch, and the frame-wide content runs give it the content face. So the grid-painted rows match the view-painted Channels rows.
- **The picked area is always Selected**, as Channels lights the open channel.

## Tests

- In `renderer/shell/page.rs`, unit tests for the mapping:
  - A heading maps to a plain `ListHeading`.
  - A fact maps to an item with its label as the name and its value as the detail.
  - A picked control is Selected and a hovered control is Hovered, while a hovered fact stays Normal.
  - Flag and Error tones show the matching `StatusDot` glyph and color.
  - A command is a plain item.
- A new `renderer/tests/shell_lists.rs`, registered in that folder's `mod.rs`:
  - With Settings in front, each area row drawn in the left panel is cell-for-cell the line of a `ListItem` with the same state, and it starts at the body's top row.
  - Page headings and items line up at `NAME_COLUMN`, and only controls report hit rects, full width.
  - With a tall `ListPitch` set (`set_list_pitch`), drawing Profile and Settings records a `ListBand` over both the left panel and the main panel. This test fails before the change.
- Existing tests in `app/settings/tests.rs`, `app/shell/tests.rs` and the desktop dock tests should pass unchanged (clicks by text position, keys, texts shown). Any that relied on the blank top row or the button columns get adjusted.

## Shipping

Use `git_start_task`, then run `cargo fmt`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` from `repos/aura-harness`, plus `bash scripts/check_file_size.sh`. Add a changelog entry in `repos/aura-harness/changelog.d/` named after the branch, then `git_ship`. If the queue reports a conflict with RUS333, RUS342, RUS330 or RUS334, pull the target branch, resolve on this branch and ship again.
