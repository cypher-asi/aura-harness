---
name: YOLO approval button with a dropdown menu
overview: The footer's approval indicator (YOLO / ASK / STRICT) becomes a text button lit like the local and context buttons. A click opens a reusable button-anchored dropdown listing every approval level, with the current one marked. Picking one switches to it.
created_at: 2026-12-04T18:17:06Z
author: 09b7f7376a30e33e923e7544fb33c4068b80c76f0139c9f7056ce87d37e9da0b
model: claude/claude-opus-5-5
machine: aura-rus373-09b7
todos:
- id: dropdown-widget
  content: Add components::menu::dropdown::Dropdown (rows, highlighted, pick, of, anchor) with selection-logic tests
  status: pending
- id: dropdown-app
  content: 'App dropdown: DropdownKind, MenuTarget::Dropdown, MenuItem::Choice, ContextMenu.dropdown, open_dropdown/run_dropdown, renderer rows'
  status: pending
- id: approval-button
  content: 'Footer approval button: split spans, fitting columns, padded lit + marked button, HoverTarget, click opens the approval dropdown'
  status: pending
- id: tests
  content: 'App and renderer tests: open, mark, pick, pick current, Escape, click outside, hover, label update'
  status: pending
- id: docs-ship
  content: Changelog fragment and design-system.md; fmt, clippy -D warnings, tests, file-size; git_ship
  status: pending
---

# YOLO approval button with a dropdown menu

The footer's approval indicator (YOLO / ASK / STRICT) becomes a text button lit like the local and context buttons. A click opens a reusable button-anchored dropdown listing every approval level, with the current one marked. Picking one switches to it.

## Todos

- [ ] Add components::menu::dropdown::Dropdown (rows, highlighted, pick, of, anchor) with selection-logic tests
- [ ] App dropdown: DropdownKind, MenuTarget::Dropdown, MenuItem::Choice, ContextMenu.dropdown, open_dropdown/run_dropdown, renderer rows
- [ ] Footer approval button: split spans, fitting columns, padded lit + marked button, HoverTarget, click opens the approval dropdown
- [ ] App and renderer tests: open, mark, pick, pick current, Escape, click outside, hover, label update
- [ ] Changelog fragment and design-system.md; fmt, clippy -D warnings, tests, file-size; git_ship

<!-- end of generated header: edit below -->

## Where this sits

The approval indicator is the first word of the footer under the input. It is drawn by `app_header::model_indicator_spans`: `YOLO`, `ASK` or `STRICT`, then ` · ` and the model. The level changes through `App::request_approval`, which sends `UiEvent::SetApproval`. The badge follows once `UiCommand::SetApproval` comes back, as for `/approval` and Shift+Tab. The app supports three levels, `ApprovalLevel::{Yolo, Ask, Strict}` (from `aura-core-modes`).

The app already has one menu machine, `app/context_menu`. It is drawn by `components::menu` and already closes on a pick, on Escape or any other key, and on a click outside. When there is no room below the anchor, it opens above it, which is the case for the footer. The placement switch's menu uses this machine but is a one-off: it has hand-written `MenuItem::RunLocal/RunCloud` and a special case for its `current` detail. Items 1 to 4 are still waiting in the merge queue on `aura/bottom-input-section-polish-2-rus373`. This item touches the same footer code, so I build it on that same branch and ship it with them (see Decisions).

## The reusable dropdown

- **Widget layer** (`aura-ui-widgets/src/components/menu/dropdown.rs`, re-exported from `components`): a `Dropdown` with the pure selection logic, independent of the app.
  - `Dropdown::new(labels, current)` builds it from the choices' labels and the current choice's index. `Dropdown::of(choices, current, label_fn)` builds it from typed values.
  - `rows()` gives the `MenuRow`s, the current one with the detail `  current` like the placement menu.
  - `highlighted()` is the row Enter would pick: the current one, else the first.
  - `pick(index)` gives the index to switch to. It is `None` for the current choice or an index out of range, so picking the current choice only closes the menu.
  - `anchor(button)` is the cell the menu opens from: the button's top-left. `place_menu` drops the menu below it, or lifts it above when there is no room, as in the footer.
- **App layer** (new `app/dropdown.rs`):
  - `DropdownKind` says what a dropdown sets. It starts with one kind, `Approval`.
  - `ContextMenu` gets an optional `dropdown`. A dropdown menu's items are `MenuItem::Choice(index)` and its target is `MenuTarget::Dropdown(kind)`.
  - `App::open_dropdown(kind, button, dropdown)` opens one on any button. Running a choice goes to `run_dropdown(kind, index)`, which maps the picked index back to a value for its kind.
  - Escape, a click outside and the keyboard all come from the existing menu machine, unchanged.
- The renderer (`renderer/context_menu.rs`) draws a dropdown's rows from `Dropdown::rows`.
- Another place only needs a new `DropdownKind` variant and its arm in `run_dropdown`. I leave the placement menu as it is: it highlights the other placement and acts directly when it cannot show a menu.

## The approval button

- Split `model_indicator_spans` into `approval_indicator_spans` and `model_indicator_spans`. The footer gets them as two parts, so the text reads as before (`ASK · qwen3:4b`).
- `hud::fitting` also reports each fitted part's start column and width. `render_footer` uses that to place the approval label's rect.
- Its button is `padded_button(rect)`: the label plus a column either side, as for the switch and the ring.
  - It is recorded as `areas.approval_button` and cleared when nothing is drawn.
  - It is lit with `surface_hover` while hovered or while its dropdown is open.
  - It carries the mark of a small `Button` with that label, RUS370's text-button mark, so the desktop lights it in `text_button_box` like the local and context buttons.
- Add `HoverTarget::ApprovalButton` and a check for it in `hovered_button`. A left click (`click_approval_button`, next to `click_placement_switch` in `mouse_taken_first`) opens the approval dropdown:
  - The rows read `YOLO`, `ASK` and `STRICT`, the current one marked and highlighted.
  - Picking another level calls `request_approval`. The label updates when `SetApproval` comes back.

## Tests

- **Widgets:** `dropdown` selection logic:
  - The current row is marked and highlighted.
  - With no current, or an out-of-range current, the first row is highlighted.
  - `pick` returns `None` for the current choice and out-of-range indexes, and the index for any other choice.
  - `of` maps typed values to labels and indexes.
  - `anchor` is the button's top-left.
- **App** (`app/dropdown` tests):
  - A click on the approval button opens a menu with all three levels, the current one marked and highlighted.
  - Picking `ASK` sends `SetApproval { level: Ask }` and closes the menu.
  - Picking the current level sends nothing and closes it.
  - Escape and a click outside close it without sending anything.
- **Renderer** (`renderer/tests/footer_buttons.rs`):
  - The approval label is one text-button run over its padded columns.
  - It lights a column either side under the pointer.
  - After `SetApproval(Strict)` the footer reads `STRICT`.
- Then fmt, clippy `-D warnings`, tests for `aura-ui-widgets`, `aura-ui-terminal`, `aura-desktop` and `aura-app`, and the file-size script. Then extend the changelog fragment and `docs/design-system.md`, and ship.

## Decisions

- **Ship with items 1 to 4 on the same queued branch.** Both edit the same footer code (`app_header.rs`, `hud/mod.rs`), so a second entry would only conflict with the first. If the queue lands the first part before I ship, `git_ship` moves these commits to a fresh branch.
- **"Every permission setting" means the three approval levels** that YOLO is one of. The permission mode (agent, plan, read-only, debug) already shows as its own footer part and is left as it is.
- **The rows read like the button** (`YOLO`, `ASK`, `STRICT`), with `current` beside the current one, as in the placement menu. The level descriptions stay in `/approval`, so the menu stays narrow.
- **The label changes when the app confirms the switch, not optimistically.** This matches `/approval` and Shift+Tab.
