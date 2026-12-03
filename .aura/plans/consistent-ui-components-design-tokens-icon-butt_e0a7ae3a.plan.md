---
name: 'Consistent UI components: design tokens, icon, button, copy button, headings, one fold motion'
overview: Put the UI's sizes, spacing, colors and motion in one design module, build shared icon, button and copy-button components on it, make every collapsible heading use them with one smooth fold and no gap after its content, and write the design-system doc with the rollout inventory.
created_at: 2026-12-03T07:09:22Z
author: ec1cdfb25a7ad7e7e1727ecd9aeaf13d8e41d81caf0212b4a46a083c2f5dbae6
model: claude/claude-opus-5-5
machine: aura-rus277-ec1c
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: tokens
  content: Add aura_ui::design and aura_ui_widgets::design tokens (spacing, IconSize, ButtonSize, FOLD motion, COPIED_FLASH, color roles) with tests; re-export and wire list_row and desktop fold to them
  status: pending
- id: components
  content: Build IconView, Button and CopyButton components with unit tests
  status: pending
- id: heading
  content: 'ListHeading: secondary-gray caps label, shared label column, trailing button with columns; update tests'
  status: pending
- id: copy-app
  content: 'Copy button registry on App: press-first hit, hover target, covered drop, flash expiry; free room in mouse.rs'
  status: pending
- id: adopt
  content: Adopt CopyButton on INFO CHANNEL/PROJECT headings and the run log; tests that the click does not toggle the heading and the check reverts
  status: pending
- id: gap
  content: Remove the blank row after section content in channel INFO and CHANNELS groups, with tests
  status: pending
- id: motion
  content: Reproduce ARCHIVED snapping in a desktop test, fix ListFold::build, and test that every collapsible shares design::fold_progress
  status: pending
- id: docs
  content: Write docs/design-system.md (tokens, components, decisions, rollout inventory), link it, add changelog entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, check_file_size.sh and tests for aura-ui, aura-ui-widgets, aura-ui-terminal, aura-desktop
  status: pending
- id: ship
  content: git_ship and report to COO2 with the inventory by area
  status: pending
---

# Consistent UI components: design tokens, icon, button, copy button, headings, one fold motion

Put the UI's sizes, spacing, colors and motion in one design module, build shared icon, button and copy-button components on it, make every collapsible heading use them with one smooth fold and no gap after its content, and write the design-system doc with the rollout inventory.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add aura_ui::design and aura_ui_widgets::design tokens (spacing, IconSize, ButtonSize, FOLD motion, COPIED_FLASH, color roles) with tests; re-export and wire list_row and desktop fold to them
- [ ] Build IconView, Button and CopyButton components with unit tests
- [ ] ListHeading: secondary-gray caps label, shared label column, trailing button with columns; update tests
- [ ] Copy button registry on App: press-first hit, hover target, covered drop, flash expiry; free room in mouse.rs
- [ ] Adopt CopyButton on INFO CHANNEL/PROJECT headings and the run log; tests that the click does not toggle the heading and the check reverts
- [ ] Remove the blank row after section content in channel INFO and CHANNELS groups, with tests
- [ ] Reproduce ARCHIVED snapping in a desktop test, fix ListFold::build, and test that every collapsible shares design::fold_progress
- [ ] Write docs/design-system.md (tokens, components, decisions, rollout inventory), link it, add changelog entry
- [ ] Run fmt, clippy -D warnings, check_file_size.sh and tests for aura-ui, aura-ui-widgets, aura-ui-terminal, aura-desktop
- [ ] git_ship and report to COO2 with the inventory by area

<!-- end of generated header: edit below -->

## How it works today

The app's UI is the terminal UI in `crates/ui/aura-ui-terminal`, drawn into a grid. The desktop window (`crates/surface/aura-desktop`) paints that same grid itself, with Carbon icons and smooth motion on top. Shared widgets live in `crates/ui/aura-ui-widgets/src/components`, and the icons in `aura_ui::icon::Icon`. All paths below are under `repos/aura-harness/`.

Several shared pieces exist already, so this pass builds on them rather than starting a second set:

- `ListHeading` (`components/list_heading.rs`) is the one heading for lists. Foldable headings put the chevron in the row's icon column and the label where item names start. Plain headings start the label one column earlier, at the icon column, so the two kinds don't line up. The label goes through `cell_style`, which forces it to `list_primary`, so headings draw in the item color instead of the secondary gray.
- `renderer/tabs` is already "the one component every tabbed panel bar draws its tabs with", and `aura-desktop/src/chrome/tabs` is its desktop counterpart.
- Copy buttons are separate strings: `code_block::copy_button`, the run log's `Copy log` with its own `copied_at` and `COPIED_FLASH`, and the desktop's `chat/code.rs`. Only the run log shows "Copied", and it only does so after the clipboard reports back.
- Fold motion is desktop-only. `aura-desktop/src/shell/pointer/turn.rs` notices a chevron flip under a click, and `ListFold::build` (`shell/pointer/fold.rs`) moves the rows over `TURN` (150 ms) with `eased`, both defined in `paint/fold.rs`. `ListFold::build` returns `None` when it cannot match the rows, and then the list jumps. That is the likely reason ARCHIVED snaps while ACTIVE glides, but the cause has not been confirmed yet.
- The gap after a section's content is a real blank row in two places: `ListRow::Blank` between channel INFO sections (`renderer/channel_info.rs`, `info_rows`) and `ChannelRow::Gap` between CHANNELS groups (`app/apps/channels/rows.rs`, `arrange`). QUEUE and HISTORY day headings also carry a blank row (`HeadingGap::Above/Below`, `DAY_HEADING_ROWS = 2`). QUEUE belongs to RUS276's merge-queue panel (`renderer/channel_queue`, `app/apps/channels/queue_rows.rs`), so those stay as they are for now.

## Phase 1: Design tokens in one place

Add `crates/ui/aura-ui/src/design.rs`. It is renderer-agnostic, so the desktop can use it directly. It holds:

- **Spacing:** `ROW_INSET` (1), `ICON_COLUMNS` (2, the aura ring's width), `ICON_GAP` (1), `NAME_COLUMN` (their sum, where every label and name starts) and `HEADING_ROWS` (1).
- **`IconSize { Small, Large }`:** `columns()` gives 2 for Small (a row's icon column) and 4 for Large (a square box with a blank on each side, as in bars). `pixels(cell_w, cell_h, line)` takes the desktop's current formulas, `shapes::icon::cell_size` for Small and `boxed_size` for Large. Those desktop functions then call it.
- **`ButtonSize { Small, Large }`:** a side padding of 1 for Small (inside rows and headings) and 2 for Large (bars and dialogs).
- **Motion:** `FOLD` (150 ms), `fold_progress(since) -> f32` (the cubic ease-out from `paint/fold.rs`) and `COPIED_FLASH` (2 s).

Add `crates/ui/aura-ui-widgets/src/design.rs`. It re-exports the above and adds the color roles as theme functions: `heading_text` (content face, `list_secondary`), `item_text` (`list_primary`), `icon_color` (`muted`), and `button_text`/`button_hover`. Export it as `aura_ui_widgets::design` and re-export it from `aura-ui-terminal/src/lib.rs` next to `components`. `list_row.rs`'s `ROW_INSET` and its icon padding then come from these tokens, with no visible change.

Desktop `paint/fold.rs` keeps `TURN` and `eased` only as `pub(crate) use` aliases of `design::FOLD` and `design::fold_progress`, so every collapsible shares one definition.

## Phase 2: Icon, button and copy-button components

These are new files in `aura-ui-widgets/src/components/`, each with unit tests (or a `tests.rs`), exported from `components/mod.rs`:

- **`icon_view.rs`:** `IconView { icon, size, color }` with `width()` and `spans(hosted, fill)`. It writes `Icon::glyph(hosted)` padded to `size.columns()`, on the terminal face so the desktop can draw it.
- **`button.rs`:** `Button` with content `Icon(Icon)`, `Label(String)` or `IconLabel(Icon, String)`, a `ButtonSize`, and `hovered`. It has `label(hosted)`, `width(hosted)` and `spans(theme, hosted)`: muted text, and the `surface_hover` fill with `list_primary` text under the pointer.
- **`copy_button.rs`:** `CopyButton { variant: Labeled | IconOnly, size, copied, hovered }`, built on `Button`.
  - Labeled reads `⧉ Copy`, or `✓ Copied` after a click. IconOnly reads `⧉`, or `✓`.
  - Both states take the same width, with the label centred, so nothing next to the button moves.
  - The check is the `✓` glyph. No Carbon `checkmark` icon is added, because that would need regenerated icon data.

## Phase 3: One heading for every header

Change `ListHeading`:

- The label is drawn uppercase in `design::heading_text`: the content face at item size, in the secondary gray. Use `fill_style(theme, state, heading_text)` instead of `cell_style`, which forces `list_primary`.
- A plain heading starts its label at `NAME_COLUMN` with a blank icon column, so plain and foldable headings line up with each other and with item rows.
- Add `with_button(CopyButton)`. The button sits at the far right, inside the inset, with the count to its left. `button_columns(width) -> Option<Range<usize>>` tells the renderer where it went.

Tests in `list_heading/tests.rs`:
- The chevron's column equals a `list_row` icon's column, and the label's column equals an item name's, for both plain and foldable headings.
- The label color is `list_secondary`.
- A label too long for the row is cut, but the count and the button are not.

Update existing heading tests that assumed the old plain-heading column or the old color, including `renderer/tests/channel_archive.rs` `heading_text`.

## Phase 4: Copy feedback and keeping the click from the parent

Add `aura-ui-terminal/src/app/copy_buttons.rs`, a per-frame registry on `App`:

- **What it holds:** `CopySpot { area: Rect, key: CopyKey, text: String, what: &'static str }` and the last copy as `Option<(CopyKey, Instant)>`.
- **Per frame:** `begin_copy_frame()` is called at the top of `renderer::render`. `add_copy_button(spot)` registers a button. `drop_covered_copy_buttons(buffer)` runs from `drop_covered`, so a menu drawn over a button takes the click.
- **On press:** `press_copy_button(column, row) -> bool` queues the text through `select.copy_pending_text` and `copy_label`, stamps the key as copied right away (immediate feedback), and asks for a redraw. `copied_recently(&key)` reads `COPIED_FLASH`. `expire_copied(now) -> bool` runs from `finish_tick` in `app/redraw.rs` and asks for one more redraw when the flash ends, so the check mark reverts.
- **Stopping the parent:** in `app/mouse.rs`, `press_panel` checks `press_copy_button` before anything else: before the selection starts, before the panel's own press, and so before any heading toggle. A click on a copy button never reaches the area underneath. `hover_target` returns a new `HoverTarget::CopyButton(index)` (`app/hit_targets.rs`), so the heading behind it isn't lit while the pointer is on the button.
- **File size:** `mouse.rs` is at exactly 500 lines. Move `hovered_inbox_or_memory` into `app/inbox/mod.rs` to make room.

Two places adopt it in this pass:

- **Channel INFO:** the CHANNEL heading gets an IconOnly Small copy button that copies the slug. The PROJECT heading gets one that copies the project folder, only when there is a folder. Both are always shown, since a button that appears only on hover would flicker as the hover moves onto it.
- **The run log's `Copy log`:** it becomes a Labeled Large `CopyButton` reading "Copy". Its feedback now comes from the shared stamp at click time. This removes `copied_at`, `COPIED_FLASH` and `COPIED_BUTTON` from `app/run_log` and `renderer/run_log`. `click_log` keeps building the log text when clicked, because rebuilding it every frame would be wasteful.

Tests go in `app/tests/copy_button.rs` (a module in `app/tests`):

- A click on the INFO CHANNEL heading's button queues the slug and leaves `channel_info_open(Channel)` unchanged.
- A click on the same heading's label still folds the section.
- The heading draws `✓` right after the click, and draws the copy icon again once the stamp is older than `COPIED_FLASH`. The test sets the stamp through a `#[cfg(test)]` helper, with no sleeping.
- A menu drawn over the button takes the click.
- The run log's tests are updated to the "Copy" label.

## Phase 5: No gap after a section's content

- In `renderer/channel_info.rs` `info_rows`, drop the `ListRow::Blank` between sections and update the doc diagram.
- In `app/apps/channels/rows.rs`, stop pushing `ChannelRow::Gap` and remove the variant along with its arms in `rows.rs`, `list.rs` and `renderer/agents/channels.rs`. Update the tests that counted the blank row.
- Add tests that INFO's rows and CHANNELS' rows have no blank row between one section's last row and the next heading.

QUEUE and HISTORY day headings share `DAY_HEADING_ROWS` with RUS276's queue code, so they keep their two rows in this pass. They are first in the rollout inventory.

## Phase 6: One smooth fold for every collapsible

- First reproduce the bug with a desktop test in `shell/pointer/tests/list_folds.rs`. Draw a channel whose MEMBERS has active and archived members, click ACTIVE and then ARCHIVED, and assert that `pointer.turning.fold` starts for each. Expect ARCHIVED to fail.
- Then trace which guard in `ListFold::build` returns `None` for it: `region`, `same_bands`, the `rows.contains(&from)` check, or `align` matching a heading row against item rows. Fix the cause there rather than special-casing ARCHIVED.
- Extend the test to every foldable heading on the side panel: ACTIVE, ARCHIVED, an archived day, and an INFO section. Each must start a fold whose progress at 25, 75 and 150 ms equals `design::fold_progress`. That is the test that every collapsible shares the same animation.
- Folding from the keyboard still switches at once. That is documented in `turn.rs` and is left unchanged.

## Phase 7: The design-system doc and the inventory

Write `docs/design-system.md` with these sections:

- **Tokens:** a table of each token, its value and where it is used.
- **Components:** `ListHeading`, `list_row`, `IconView`, `Button`, `CopyButton`, the tabs (`renderer/tabs`, desktop `chrome/tabs`), and the fold motion.
- **Decisions:** the choices from the next section.
- **Rollout inventory:** grouped by area, naming files.

Link it from `crates/ui/aura-ui-terminal/STYLEGUIDE.md` and `docs/theming.md`. Add `changelog.d/<branch-suffix>.md` under `repos/aura-harness/`.

## Decisions

- Header text is the secondary gray (`list_secondary`) in capitals, on the content face at item size. The count stays `muted`.
- Plain and foldable headings start their label at the same column (`NAME_COLUMN`). Plain headings leave the icon column blank.
- Button sizes differ only in padding, 1 column for Small and 2 for Large. Both are one row tall.
- A copy button keeps the same width in both states, and the copied state lasts 2 s.
- The copied mark is the `✓` glyph, not a new Carbon icon.
- INFO's copy buttons are always shown, not only on hover.
- The run log's button reads "Copy", like every other copy button.
- Code-block copy buttons (terminal and desktop) keep their current look until the rollout. Their hit check in `drop_covered_code_copies` compares the drawn text, so they move together with that code.
- QUEUE and HISTORY day headings keep their blank row until RUS276's queue work lands.

## Rollout inventory (draft, finalized in the doc)

| Area | Files | What to switch |
|---|---|---|
| Left panel | `renderer/agents/{projects,roster,channels,archive,sections,workflows,integrations,integrations/vault}.rs`, `renderer/agents/bench/`, `renderer/side_list.rs`, `components/agent_row.rs` (`AgentButton`) | Row buttons to `Button` or `IconView`. Vault's plain headings pick up the new label column. |
| Info and side panel | `renderer/channel_queue/*` and `app/apps/channels/queue_rows.rs` (after RUS276), `renderer/channel_history.rs`, `renderer/day_heading.rs`, `renderer/channel_side.rs`, `renderer/members.rs`, `renderer/memory.rs`, `renderer/inbox/`, `renderer/processes.rs`, `renderer/policies.rs`, `renderer/host_tab.rs` (hand-drawn buttons), `renderer/repo_tab/{strip,rows}.rs` (filter strip to tabs), `renderer/sandbox.rs`, `renderer/record_panel.rs`, `renderer/tasks/` | Day headings without a gap, buttons, the REPO strip onto `renderer/tabs`, hand-drawn chevrons. |
| Chat column | `renderer/chat_panel/rows.rs`, `renderer/chat_lines/{group,codes}.rs`, `renderer/segments.rs`, `components/code_block/`, `renderer/boot/`, `renderer/activity/`, `renderer/queue_panel/`, `renderer/todo_drawer/`, `renderer/list_drawer/`, `renderer/plan_bar/`, `renderer/plan_doc/`, `renderer/input/draw.rs` (attach and stop buttons), `renderer/flow/`, `renderer/graph.rs`, `renderer/detail/`, `app/chat_tabs/` | Code copy to `CopyButton`, hand-drawn `▾`/`▸` to the heading, buttons. |
| Header and chrome | `renderer/app_header.rs`, `renderer/header/`, `renderer/chrome.rs`, `components/header.rs` | Expand, close and scope buttons to `Button` or `IconView` Large. |
| Settings and pages | `renderer/shell/{page,dock}.rs`, `app/settings/`, `app/profile.rs` | Page headings to `ListHeading`, row actions to `Button`. |
| Menus and dialogs | `renderer/modals/*`, `renderer/context_menu.rs`, `renderer/slash_menu.rs`, `renderer/mention_menu.rs`, `components/modal/`, `components/menu/` | Choice buttons to `Button` Large. |
| Desktop | `chat/code.rs` (native chat copy), `chrome/tabs/`, `tab_bar.rs`, `shapes/icon.rs` | Use `CopyButton` behavior, `IconSize`, and `design` motion for the tab swipe. |

## Checks before shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`

No dependency changes, so no hakari.

Then call `git_ship`. The final report to COO2 includes the inventory grouped by area.
