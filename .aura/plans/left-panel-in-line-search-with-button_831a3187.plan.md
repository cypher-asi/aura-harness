---
name: Left panel in-line search with + button
overview: Give every agents-panel tab a shared search row as its first line that filters the tab's list live. The bottom "+ New …" rows go away and their action moves to a + inside the search row.
created_at: 2026-12-04T15:31:39Z
author: 76a9d554bb3803a56df80e8de722abf07b86198f713093d799d290240a8412d8
model: claude/claude-opus-5-5
machine: aura-rus360-76a9
todos:
- id: widget
  content: Add SearchField widget in aura-ui-widgets (icon, placeholder/query with lit caret, optional + Button) with tests
  status: pending
- id: view
  content: Add ListView::search and Body::with_search; draw search line first, heads include row 0, PaneView rows start at search row
  status: pending
- id: state
  content: 'Add app/list_search module: SearchList, ListSearch, Searches on App, matching helpers'
  status: pending
- id: input
  content: 'Wire focus/keys/paste/pointer: list_search_key, list_search_mouse, HoverTarget::ListSearch, act_agents/hover/menu intercepts, hide chat cursor'
  status: pending
- id: layout
  content: Replace split_pinned with split_search (list_items_led) and record + cells via set_new_*_area
  status: pending
- id: filter-tree
  content: 'Filter row-model tabs: channels arrange, project_rows, bench_rows, archive_rows (folds ignored while searching)'
  status: pending
- id: filter-flat
  content: 'Filter flat tabs via shown indices: roster, workflows, integrations, vault (render, *_row_at, scroll sync)'
  status: pending
- id: renderers
  content: Update each tab renderer to draw the search row and drop the + New pinned rows; update module docs
  status: pending
- id: tests
  content: Add filtering and + action tests; update terminal and desktop tests that expected New rows
  status: pending
- id: ship
  content: Changelog entry, fmt/clippy/tests/check_file_size, pull main, resolve conflicts, git_ship
  status: pending
---

# Left panel in-line search with + button

Give every agents-panel tab a shared search row as its first line that filters the tab's list live. The bottom "+ New …" rows go away and their action moves to a + inside the search row.

## Todos

- [ ] Add SearchField widget in aura-ui-widgets (icon, placeholder/query with lit caret, optional + Button) with tests
- [ ] Add ListView::search and Body::with_search; draw search line first, heads include row 0, PaneView rows start at search row
- [ ] Add app/list_search module: SearchList, ListSearch, Searches on App, matching helpers
- [ ] Wire focus/keys/paste/pointer: list_search_key, list_search_mouse, HoverTarget::ListSearch, act_agents/hover/menu intercepts, hide chat cursor
- [ ] Replace split_pinned with split_search (list_items_led) and record + cells via set_new_*_area
- [ ] Filter row-model tabs: channels arrange, project_rows, bench_rows, archive_rows (folds ignored while searching)
- [ ] Filter flat tabs via shown indices: roster, workflows, integrations, vault (render, *_row_at, scroll sync)
- [ ] Update each tab renderer to draw the search row and drop the + New pinned rows; update module docs
- [ ] Add filtering and + action tests; update terminal and desktop tests that expected New rows
- [ ] Changelog entry, fmt/clippy/tests/check_file_size, pull main, resolve conflicts, git_ship

<!-- end of generated header: edit below -->

## How the left panel works today

The desktop app paints the terminal UI (`aura-ui-terminal`) in a GPU window. Each agents-panel tab is drawn by a module under `crates/ui/aura-ui-terminal/src/renderer/agents/`: `channels.rs`, `projects.rs`, `roster.rs` (AGENTS), `workflows.rs`, `bench/mod.rs`, `integrations.rs` with `integrations/vault.rs`, and `archive.rs`. Each tab builds a `ListView` (`src/view.rs`) and draws it through `Body::draw_rows` (`renderer/chrome.rs`). That call also hands the view to the desktop as a `PaneView`, and the desktop paints the view itself (`aura-desktop/src/paint/panels.rs`).

The "+ New …" rows are a `ListView::pinned` item on the body's bottom row, placed by `split_pinned` in `renderer/agents/mod.rs`. Each tab records that row's area with a `set_new_*_area` setter. The tab's hit test (`channel_row_at`, `definition_row_at`, `workflow_row_at`, `bench_row_at`, `vault_row_at`, `project_row_at`) maps a press in that area to the "new" index. The click handlers then run the action: `start_new_channel`, `prompt_new_project`, `edit_definition(None)`, `ask_workflow_name(None)`, the bench form, or the vault's add menu.

Text typed into a list row already has a pattern to follow. Renaming a channel group (`app/apps/channels/rename.rs`) takes keys before the chat input in `handle_key`, edits with the shared `edit_line` (`app/line_edit.rs`), and is dropped by a press elsewhere through `mouse_before_panels`. The heading draws its caret as a lit cell (`HeadingEdit`, `list_heading.rs`). That is the app's existing in-list input style, and the search row reuses it.

## One shared search row

The new widget is `SearchField`, in `crates/ui/aura-ui-widgets/src/components/search_field.rs`, exported from `components/mod.rs`. It returns the row as one `Line`, laid out on the design columns every list row uses:

```text
 ⌕  Search channels                 +
```

- The row starts with `ROW_INSET`. The icon column holds `Icon::Search` in the icon gray, as `row_icon` draws icons.
- Text starts at `NAME_COLUMN`. An empty, unfocused field shows the muted placeholder. A focused field shows the query in the item text style, with the caret as a lit cell. It reuses `caret_on_boundary` and `split_at_caret` from `list_heading.rs`, made `pub(super)` rather than copied.
- At the right end sits the same small `Button` of `Icon::Add` that a project row uses for its +. It lights on hover and follows the host icons, so RUS357's icon-button padding applies to it as well. A field with no add action draws no button.
- `SearchField::button_columns(width)` returns where the + falls, so the app hit-tests the cells that were drawn.

`ListView` gets `pub search: Option<SearchField>`. `lines()` emits the search line first; under it go the rows, or the empty or "No matches." line. `heading_lines()` returns line 0 for the search row and moves the other headings down by one. `with_icons()` sets the field's icons. `Body` gets `with_search(row)`, and `draw_rows` handles it this way:

- It draws the search line plus the list into the search row and the rows together.
- It hands the desktop a `PaneView` whose rows start at the search row, so the desktop paints it natively.
- It keeps the scrollbar beside the list rows only.

**Row height on the desktop.** A new helper `split_search` in `renderer/agents/mod.rs` replaces `split_pinned` / `split_pinned_items`. It uses `App::list_items_led`, the helper QUEUE uses for its target row. The search row becomes the band's head (row 0), so the desktop draws it one single-line list row tall, the same height as headings. The list items under it keep their usual pitch. No desktop paint code changes.

## Search state, keys and pointer

A new module `app/list_search/` (with `mod.rs`, `input.rs` and `tests.rs`) holds the shared state:

- `SearchList` names one searchable list: Channels, Projects, Roster, Workflows, Bench, Integrations, Archive and Vault. Each has its own placeholder, such as "Search channels" or "Search secrets".
- `ListSearch` holds the text and the caret. Its `needle()` trims the query and lowercases it, and returns `None` when the query is empty. `name_matches(needle, name)` does a case-insensitive substring match. A helper, `shown_indices`, returns the matching indices of a flat slice.
- `Searches` sits in a new `App` field. It keeps one `ListSearch` per `SearchList` (the query per tab), the focused list, and where the search row was drawn this frame.

Focus works like this:

- **Focus:** a left press on the search row, away from the +, focuses it with the caret at the end. `act_agents` and `hovered_agents_panel` check the search row before the list. `hovered_agents_panel` returns a new `HoverTarget::ListSearch`, which `panel_input.rs` treats as chrome. `open_context_menu` opens no row menu on it.
- **Keys:** `handle_key` gives keys to `list_search_key` right after `group_rename_key`. Enter, Tab, Up and Down leave the field and keep the query. Esc clears the query and leaves. Every other key goes through the shared `edit_line`, so the field picks up RUS356's Ctrl+A and other line-edit changes. `handle_paste` inserts into the focused field, joined to one line.
- **Pointer:** `list_search_mouse` runs in `mouse_before_panels`. A press anywhere else drops focus, keeps the query, and lets the press go on to what it hit.
- **Tab switch:** changing the agents tab drops focus. Each tab's query stays.
- **Cursor:** while the field has focus, the chat input's cursor is not placed (`renderer/input/draw.rs` `place_cursor`).
- **Query change:** a change re-filters the list and resets its scroll to 0. Channels re-run `arrange`.

After pulling main, check whether RUS356 landed a shared right-click menu for text inputs. If it did, wire the search row's right click to it.

## Filtering each tab

Lists that already build a row model are filtered inside it. That way rendering, hover, click and drag all keep using the same indices. Flat lists map the screen position through `shown_indices` in their `*_row_at` hit test, and render the same shown indices.

| Tab | Matches on | Where | + action |
|---|---|---|---|
| CHANNELS | channel slug | `ChannelState::arrange` (takes the query); a group heading shows when it holds a match and opens while searching | `start_new_channel` |
| PROJECTS | agent name, project name | `App::project_rows`; folds are ignored while searching; a matching project keeps its agents; a project with matching agents keeps its header | `prompt_new_project` |
| AGENTS | definition name | `shown_definitions` in `roster.rs`, `definition_row_at`, `sync_definitions_scroll` | `edit_definition(None)` |
| WORKFLOWS | workflow name | `shown_workflows`, `workflow_row_at`, the scroll sync | `ask_workflow_name(None)` |
| BENCH | benchmark name | `App::bench_rows` (a kept bench keeps its unfolded agents) | the bench form |
| INTEGRATIONS | integration name | `shown_integrations`, `integration_row_at` | none; "› Vault" stays pinned (it is navigation, not "new") |
| VAULT (entries) | entry name | `shown_vault_entries`, `vault_row_at` | the old "Add secret…" vault menu |
| ARCHIVE | agent name | `App::archive_rows`; all agents are searched, days open while searching | none |

For the + itself, each tab records the button's cells through its existing `set_new_*_area` setter, or `set_workflow_areas` / `set_vault_areas` for the second area. Because of that, the existing hit tests, hover lighting and click handlers run the old "new" action unchanged. The renderers stop drawing the "+ New …" pinned row (`new_row` and its callers go). The tabs' module docs and diagrams are updated to show the search row.

## Decisions

- **Matching:** a case-insensitive substring match on the name the row shows, with the query trimmed. An empty query shows everything. A query with no results shows a quiet muted "No matches." line, drawn like the list's empty text.
- **Query per tab:** each tab keeps its own query while you switch tabs. The vault screen has its own query.
- **Folds and groups:** while a query is active, folded projects, groups and archive days are searched and shown open. The saved fold state does not change.
- **Drag to reorder:** dragging channels and projects is off while a query filters the list, because the hidden rows would make the drop position unclear. A press still opens the row.
- **Tabs with no "new" action:** ARCHIVE and INTEGRATIONS draw the search row without a +. INTEGRATIONS keeps "› Vault" pinned. The vault's audit view keeps "‹ Vault" pinned and has no search row, since it is a drill-down, not a tab.
- **Esc and Enter:** Esc clears the query and leaves the field. Enter leaves the field and keeps the query.

## Tests

- **Widgets (`search_field` tests):** the placeholder appears when empty; the query and lit caret appear when focused; the + sits in the last columns only when there is an add action; a narrow width stays one line.
- **App (`list_search/tests.rs`):** the filter on every tab is case-insensitive, an empty query shows all, and a non-match leaves the list empty. Queries are kept per tab across tab switches. Typing, Esc and Enter behave as decided. A press elsewhere drops focus. A click on the recorded + area runs the old action: the channel form opens, the folder picker opens, `EditDefinition(None)` is sent, the workflow name prompt opens, and the bench form shows.
- **Renderer:** every agents tab draws the search row first, with its placeholder, and no "+ New …" bottom row. "No matches." shows for a query with no results.
- **Existing tests:** tests that read "New channel" and the like get updated. That includes `aura-desktop/src/shell/snapshot/agents_tabs.rs`, which will now read the placeholders, and any renderer, band or pointer tests that assumed the pinned new rows.

## Shipping

The changelog entry goes in `repos/aura-harness/changelog.d/left-panel-tabs-in-line-search-with-butt-rus360.md`. Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh` from `repos/aura-harness`. Before shipping, pull main and resolve conflicts with RUS351, RUS353, RUS356 and RUS357. Then ship with `git_ship`.
