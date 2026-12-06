---
name: 'Context menus: wider, no ellipsis when room'
overview: Give the one shared menu component (aura-ui-widgets `components::menu`, which both the terminal UI and the desktop draw) comfortable padding, a minimum width and a wider submenu-arrow gap, cut labels with "…" only when the screen is too narrow, and drop the trailing "…" from every menu label. Record the values and the no-ellipsis rule in STYLEGUIDE.md and the design system.
created_at: 2026-12-05T23:59:23Z
author: e927556abf48c591c7c5b68cc2035b386034ad7fdf5317dbcbcb9ab0aa754bdb
model: claude/claude-opus-5-5
machine: aura-rus511-e927
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: component
  content: Add PAD/MIN_WIDTH/MARK_GAP in look.rs, fit.rs row fitting, width-aware menu_lines and layout
  status: pending
- id: component-tests
  content: Add tests/sizing.rs for width, padding, narrow truncation and on-screen placement; update old width tests
  status: pending
- id: labels
  content: Drop trailing … from menu labels and fix tests and comments quoting them
  status: pending
- id: app-tests
  content: Add terminal app and desktop tests for label text and menu width
  status: pending
- id: docs
  content: Record sizing and the no-ellipsis rule in STYLEGUIDE.md, design-system.md, docs and changelog.d
  status: pending
- id: announce
  content: Post the sizing constants and label rule to the channel for RUS506/509/510
  status: pending
- id: verify-ship
  content: Run fmt, clippy, tests and file-size check, then git_ship
  status: pending
---

# Context menus: wider, no ellipsis when room

Give the one shared menu component (aura-ui-widgets `components::menu`, which both the terminal UI and the desktop draw) comfortable padding, a minimum width and a wider submenu-arrow gap, cut labels with "…" only when the screen is too narrow, and drop the trailing "…" from every menu label. Record the values and the no-ellipsis rule in STYLEGUIDE.md and the design system.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add PAD/MIN_WIDTH/MARK_GAP in look.rs, fit.rs row fitting, width-aware menu_lines and layout
- [ ] Add tests/sizing.rs for width, padding, narrow truncation and on-screen placement; update old width tests
- [ ] Drop trailing … from menu labels and fix tests and comments quoting them
- [ ] Add terminal app and desktop tests for label text and menu width
- [ ] Record sizing and the no-ellipsis rule in STYLEGUIDE.md, design-system.md, docs and changelog.d
- [ ] Post the sizing constants and label rule to the channel for RUS506/509/510
- [ ] Run fmt, clippy, tests and file-size check, then git_ship

<!-- end of generated header: edit below -->

## How menus are sized today

Every right-click menu in both apps goes through one component, `crates/ui/aura-ui-widgets/src/components/menu/` (re-exported as `aura_ui_terminal::components::menu`). The app's `ContextMenu` (`renderer/context_menu.rs`), the power menu (`renderer/modals/power.rs`) and every `Dropdown` hand it rows; `place_menu` and `place_submenu` size and place the box, and `render_menu` draws it. The desktop does not lay menus out itself: `aura-desktop/src/paint/menu_card.rs` paints the same cells by the pixel, so a box that is wider in cells is wider on the desktop too. RUS509's and RUS510's new menus add items to `ContextMenu`, so they pick up anything done in the component.

The box is sized tight to the text: `look.rs` has `GUTTER = " "` (one column each side) and `MARK_GAP = 2`, and `layout::inner_width` is the widest row plus two gutters, with no minimum. When the screen is narrower than that, `box_size` clamps the box but `menu_lines` still lays rows out at the natural width, so the paragraph just clips with no "…". Labels of actions that ask for more end in "…" (`Edit channel…`, `Archive channel…`, `Remove project…`, `Connect…`, `Rename…`, `Delete…`, `Edit…`, `Kill…`, `Rotate…`, `Copy value…`, `Rekey vault…`, `Force quit…`, and the vault submenu's `Integrations…` and `Host-bound…`), which the user reads as truncation.

## The new sizing, in the component

The values follow the existing spacing scale in `docs/design-system.md` (`ROW_INSET` 1, `ButtonSize::Large` padding 2, `NAME_COLUMN` 4). In `look.rs`, replacing `GUTTER`, as `pub` constants so the zui kit `Menu` migration can import them:

| Constant | Value | Meaning |
|---|---|---|
| `PAD` | 2 columns | Blank each side of a row's words inside the frame, as a large button's padding |
| `MIN_WIDTH` | 24 columns | Least width inside the frame (26 with the frame) |
| `MARK_GAP` | 4 columns | Least blank between a label and the submenu mark `›` |
| `TIGHT_PAD`, `TIGHT_MARK_GAP` | 1 and 1 | The fallback when the screen is too narrow for the comfortable box |

`layout.rs`: the natural inner width becomes the widest row at `MARK_GAP` plus `2 * PAD`, raised to `MIN_WIDTH`; `box_size` still clamps to the screen, and `place_menu` and `place_submenu` keep moving the box left and up so it stays on screen.

A new private module `fit.rs` lays one row into the width it really got:
- The menu picks its spacing once, so labels stay aligned: comfortable when the widest row fits at `PAD` and `MARK_GAP`, else tight.
- A submenu row keeps its mark and the gap; the label is cut to what is left.
- A row with a detail (`  current`, a workspace title, `  ✓`) keeps its label first and cuts the detail to what remains.
- Cutting (`cut(text, width)`) returns the text when it fits, else the widest prefix of `width - 1` columns plus `…`, and nothing for width 0. It measures with `unicode-width`, as the module already does.
- Every line is exactly the inner width, so the highlight still runs border to border.

`menu_lines` takes the inner width (`menu_lines(rows, inner, (selected, icons), theme)`), and `render_menu` passes `area.width - 2`, so what is drawn always matches the box placed. The module doc's diagram and the doc comments are updated to the new spacing. `tests.rs` moves to `tests/mod.rs` with the new tests in `tests/sizing.rs` to stay under 500 lines.

## Labels lose the trailing "…"

Drop the "…" from every menu label listed above: `app/context_menu/open.rs` (`menu_label`, `vault_or_text_label`), `app/power/mod.rs` (`Force quit`) and `app/apps/vault/menu.rs` (`Integrations`, `Host-bound`). Fix the tests and doc comments that quote the old labels, in the terminal crate (`context_menu/tests/*`, `tests/channel_menu.rs`, `tests/integrations.rs`, `power/tests.rs`, `workflow/menu_tests.rs`, `renderer/tests/integrations_panel.rs`, and comments in `channel_info.rs`, `form_modal`, `channel_form`, `groups.rs`, `workspace.rs`, `integrations.rs`, `rename.rs`, `vault/mod.rs`), in the desktop (`router/tests/selection.rs`, `shell/pointer/tests/menus.rs`) and in `aura-app/src/event_loop/channel_target.rs`. Group names cut by `truncate(…, MAX_TITLE)` in `renderer/context_menu.rs` keep their real "…".

## Tests

- In the component (`tests/sizing.rs`): the channel menu's rows give a box of the natural width at `PAD` or `MIN_WIDTH`, whichever is larger, plus the frame; each line starts with `PAD` blanks before its label; the submenu row has at least `MARK_GAP` blanks before `›` and `PAD` after it; short labels still get `MIN_WIDTH`; on an 80 × 24 screen no row contains "…".
- Narrow screens: on a 14-column screen the box is 14 wide and fits, padding falls to `TIGHT_PAD`, a long label ends in "…", the submenu mark is still drawn, and every line is exactly the inner width; a detail is cut before the label.
- On screen: menus anchored at the right and bottom edges of 80 × 24, and on a tiny 10 × 4 screen, lie inside the screen, submenus too.
- Existing tests that assert the old exact widths (`a_menu_opens_below_and_right_of_the_cell_clicked` and any app or desktop tests that depend on menu width) are updated to the new values, not loosened.
- In the terminal app: `test_a_channels_menu_offers_edit_and_archive` reads `Edit channel` and `Archive channel`, the drawn menu rows have no "…", and the menu's area (`context_menu_areas`) is at least `MIN_WIDTH + 2` wide. A new test in `context_menu/tests/menus.rs` checks that no `menu_label` of any item, nor the power menu's labels, ends in "…".
- In the desktop: `right_clicking_a_project_opens_its_menu` also asserts `Remove project` with no "…" and the painted menu card at least `(MIN_WIDTH + 2) * cell.width` wide.

## Style guide and docs

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the Right-click menus bullet under Interactive Elements: record `PAD` 2, `MIN_WIDTH` 24, `MARK_GAP` 4 and the tight fallback, and the rule that menu labels never end in "…" (an item that opens a dialog or asks first is still a plain verb); "…" in a menu only marks a label cut because the window is too narrow. Update the label quotes at the Workflows, Channel Groups and Integrations sections.
- `docs/design-system.md`: the Context menu component entry gets the same sizing and rule.
- `docs/integrations.md` and `docs/target-branch.md` quote the new labels; historical design notes in `docs/render-network-and-vault.md` stay as written.
- A changelog entry in `repos/aura-harness/changelog.d/<branch suffix>.md`.

## Coordination and what could go wrong

RUS506's zui batch 8 moves menus onto kit `Menu` views; zui has no min-width declaration today, so I leave zui alone and post one channel decision naming `components::menu::look::{PAD, MIN_WIDTH, MARK_GAP}` and the no-"…" rule, so batch 8 and RUS509/RUS510's menus follow it. Tests elsewhere that place things by the old menu width may fail; they get fixed to the new numbers. The footer approval dropdown also grows to the minimum width, which is intended (every menu). Checks run from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`, and `bash scripts/check_file_size.sh`, then ship through the merge queue.
