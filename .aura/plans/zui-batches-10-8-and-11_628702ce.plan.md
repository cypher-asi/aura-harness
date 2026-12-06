---
name: zui batches 10, 8 and 11
overview: 'Finish moving the aura desktop app''s UI onto zui in three batches, each on its own branch and landed through the merge queue before the next starts: 10 (the chat), 8 (menus and modals, with a zui min-width setting for menus) and 11 (close-out: marks, popup thumb, dead design code, docs, empty allowlist, trimmed goldens).'
created_at: 2026-12-06T01:53:45Z
author: 4afe8052f1a3a105662f70347483addfe6a4df67e882ae28cd7377c15b051467
model: claude/claude-opus-5-5
machine: aura-rus531-4afe
todos:
- id: b10-scan
  content: 'Batch 10 branch: tighten the zui_only scan, list the hidden painters by batch, allow tag 11'
  status: pending
- id: b10-goldens
  content: 'Batch 10: witness chat modules into golden/chat and bless desktop chat pixel goldens on the old code'
  status: pending
- id: b10-terminal
  content: 'Batch 10: move terminal and widgets chat files onto cell_lines/frame; delete dead ToolCard/InputField'
  status: pending
- id: b10-desktop
  content: 'Batch 10: add zui_paint rgba/icon helper and move desktop chat files onto zui_paint'
  status: pending
- id: b10-ship
  content: 'Batch 10: allowlist, design.md, changelog, full checks, git_ship and merge'
  status: pending
- id: b8-zui
  content: 'Batch 8: zui min_width property, menu token and kit rule with tests and changelog'
  status: pending
- id: b8-move
  content: 'Batch 8: goldens first, then menus, modals, backdrop, slash/mention, menu_card onto zui'
  status: pending
- id: b8-ship
  content: 'Batch 8: allowlist, design.md, changelogs, full checks, git_ship and merge'
  status: pending
- id: b11-marks
  content: 'Batch 11: replace button marks, ICON_MARK, SHIMMER_MARK with carried regions'
  status: pending
- id: b11-thumb
  content: 'Batch 11: shared terminal thumb for popup and modal; delete superseded design and motion code'
  status: pending
- id: b11-docs
  content: 'Batch 11: rewrite docs/design-system.md around zui; empty the allowlist'
  status: pending
- id: b11-goldens
  content: 'Batch 11: trim golden snapshots by the recorded rule, full checks, git_ship and merge'
  status: pending
---

# zui batches 10, 8 and 11

Finish moving the aura desktop app's UI onto zui in three batches, each on its own branch and landed through the merge queue before the next starts: 10 (the chat), 8 (menus and modals, with a zui min-width setting for menus) and 11 (close-out: marks, popup thumb, dead design code, docs, empty allowlist, trimmed goldens).

## Todos

- [ ] Batch 10 branch: tighten the zui_only scan, list the hidden painters by batch, allow tag 11
- [ ] Batch 10: witness chat modules into golden/chat and bless desktop chat pixel goldens on the old code
- [ ] Batch 10: move terminal and widgets chat files onto cell_lines/frame; delete dead ToolCard/InputField
- [ ] Batch 10: add zui_paint rgba/icon helper and move desktop chat files onto zui_paint
- [ ] Batch 10: allowlist, design.md, changelog, full checks, git_ship and merge
- [ ] Batch 8: zui min_width property, menu token and kit rule with tests and changelog
- [ ] Batch 8: goldens first, then menus, modals, backdrop, slash/mention, menu_card onto zui
- [ ] Batch 8: allowlist, design.md, changelogs, full checks, git_ship and merge
- [ ] Batch 11: replace button marks, ICON_MARK, SHIMMER_MARK with carried regions
- [ ] Batch 11: shared terminal thumb for popup and modal; delete superseded design and motion code
- [ ] Batch 11: rewrite docs/design-system.md around zui; empty the allowlist
- [ ] Batch 11: trim golden snapshots by the recorded rule, full checks, git_ship and merge

<!-- end of generated header: edit below -->

## Where things stand

RUS512 landed batches 5c, 6, 7 and 9. `crates/surface/aura-desktop/tests/it/zui_only/allowlist.rs` still lists 35 files: 29 tagged 10 (the chat) and 6 tagged 8 (menus and modals). Each of them makes only a handful of painting calls (about 50 in all), and they fall into a few kinds:

- **Terminal cells.** `frame.render_widget(Paragraph…)`, `set_line`, `set_span` and `cell_mut` in `chat_panel/*`, `input/*`, `app/host_chat.rs`, `panel_input.rs` and `selection.rs`. They move onto `zui_look::cell_lines` (`paragraph`, `paragraph_on`, `write`, `plot`, `host`) and `zui_look::frame` (`draw_box`, `clear`), the same way batches 6, 7 and 9 did.
- **Desktop quads.** `Quad::solid`, `fill` and `icon_in` in `chat/*`, `paint/cursor.rs`, `paint/notice.rs`, `paint/text_slide.rs` and `paint/menu_card.rs`. They move onto `zui_paint::solid` (a display-list `Rect`) and `zui_paint::shapes` (an `Icon` item). Some call sites insert a rounded quad at an index or take an rgba `[u8; 4]`, so I'll add a small `zui_paint` helper that returns the boxes a `Rect` item paints, with rgba and a radius. An icon goes in as an `Item::Icon` on the centred square `icon_in` used.
- **Scratch buffers on the desktop.** `chat/block.rs`, `chat/code.rs` and `chat/fold.rs` call `buffer.set_line` on a one-row scratch grid. They change to `cell_lines::paragraph`.

I keep following the decisions in `repos/zui/docs/design.md`: no `Node::backdrop`, span builders stay span builders, `PanelList::held_mut`, and the button marks wait for batch 11. Each batch adds its own status paragraph and decisions there.

## The scanner misses some painting files

`scan::paints` stops reading a file at the first `#[cfg(test)]` followed by `mod tests`. That includes the one-line declaration `#[cfg(test)] mod tests;`, which usually sits near the top of a `mod.rs`. Because of this, painters that are not on the list slip past it: `chat/attach/mod.rs`, `chat/plan_card/mod.rs`, `renderer/channel_welcome/mod.rs`, `menu/mod.rs` and `modal/mod.rs`. It also misses widgets drawn with `Widget::render` or `StatefulWidget::render` instead of `frame.render_widget`. That covers `chat_panel/below.rs`, `modals/image.rs`, `popup.rs`'s thumb and `modal/mod.rs`.

So an "empty allowlist" would not be true yet. Batch 10 therefore opens by tightening the scan:

- Only an inline `mod tests {` ends the scan.
- A file that brings ratatui's `Widget` or `StatefulWidget` trait into scope counts as painting. The `zui_look` backend is exempt by name.
- The newly found files go on the list under their batches: 10 for attach, plan card, channel welcome and `below.rs`; 8 for `menu/mod.rs` and `modal/mod.rs`; 11 for `popup.rs` (the thumb).
- `every_allowlisted_file_names_the_batch_that_moves_it` accepts 11.
- The scan's own test gets cases for both holes.

I'll post this finding in the channel when the build starts.

## Batch 10: the chat

Branch: `git_start_task("zui batch 10 chat")`, after pulling main. RUS527 (plan card), RUS530 (agent top bar) and RUS519 (hover popup stats) are working nearby, so I pull before touching `plan_card` and keep whatever of theirs has landed.

1. **Record goldens first.** Add the chat's test modules to `WATCHED` in `aura-ui-terminal/src/golden_tests.rs`, in a `chat` folder: `renderer::chat_panel::`, `renderer::input::`, `renderer::channel_welcome::`, the chat, input, selection, links, tail-scroll and welcome modules under `renderer::tests::` and `app::tests::`, and `app::host_chat`, `app::selection` and `app::panel_input`. Then record them. For the desktop, add `chat/golden_tests.rs`, which draws hosted chats with the `chat/tests.rs` helpers through `golden::check_layers`. It covers a reply with the `CODE` fixture (code shade, copy icon, quote bars, rule, table), the copied flash on a block and on a row, a selection, a hovered link, attachments, the plan card, the header avatar, the inbox, the input with a selection and its caret, a notice, and a text slide part-way. These are blessed with `AURA_DESKTOP_BLESS=1` on the code before any change.
2. **Terminal and widgets.** Migrate the terminal files tagged 10, plus `channel_welcome` and `below.rs`, onto `cell_lines` and `frame`. In `aura-ui-widgets`, `ToolCard` and `InputField` are only re-exported and nothing draws them, so they are deleted along with their re-exports in `aura-ui-terminal/src/lib.rs`. The same goes for `DiffView::render` and `Message::render` if they turn out to have no caller outside their own tests; if they do have callers, they move onto `cell_lines` instead.
3. **Desktop.** Migrate the desktop files tagged 10, plus `attach` and `plan_card`, onto the `zui_paint` helpers. RUS507's live-row change (dea9f087) and its `native_tail_scroll` and `live_tail_scroll` tests stay untouched.
4. **Close the batch.** Take the files off the allowlist and add batch 10's status to `design.md`. Write `repos/aura-harness/changelog.d/<branch>.md`. Run the checks listed below, then `git_ship` and wait for the merge.

Steps 2 and 3 touch different files, so they can run as two subagents side by side once step 1 has landed on the branch. The `zui_paint` helper is written first, by me.

## Batch 8: menus and modals

Branch: `git_start_task("zui batch 8 menus modals")` from the main that includes batch 10. RUS521, RUS522 and RUS528 are working on the channel modals, so I pull main first.

- **zui gets a minimum width.** This lives in `repos/zui`. `Declarations::min_width` becomes a style property, and layout sizes a node at least that wide, but never wider than the room its parent gives it. That is what lets a narrow screen fall back. A well-known token `SIZE_MENU_MIN_WIDTH` goes into `zui::style::token`, and the kit's `menu` rule uses it. The change comes with layout and menu tests and a `repos/zui/changelog.d` entry.
- **The aura menu's width comes from zui.** `aura_ui::zui_look` sets the token to `MIN_WIDTH` plus the frame (in cells), and the desktop theme sets it in pixels. `menu/layout.rs`'s `box_size` lays the menu node out instead of applying `.max(MIN_WIDTH)` in `fit::natural_inner`.
- **What stays exactly as it is:** RUS511's spacing (PAD 2, MARK_GAP 4, MIN_WIDTH 24, the tight fallback to 1, no "…" when a label fits) and `fit.rs` with its sizing and no-ellipsis tests. RUS510's to-do drawer and queue menus, RUS509's agent menu, and their tests, are also kept.
- **Drawing.**
  - `render_menu` draws a covering popup box (`frame::draw_box` with the popup edges), its rows through `cell_lines::paragraph`, and the full-bleed highlight on the side cells through `cell_lines::paragraph_on`.
  - In `look.rs`, the `Block` frame goes and `fill` is renamed `card`.
  - `modal/backdrop.rs` becomes `frame::clear` with the theme's background.
  - `modal/mod.rs` swaps its ratatui `Block`, `Paragraph` and `Scrollbar` for `frame` and `cell_lines`, with the shared terminal thumb described below.
  - `slash_menu`, `mention_menu`, `modals/context.rs` (its local `fill` is renamed) and `modals/image.rs` go the same way.
  - The desktop's `paint/menu_card.rs` fills through `zui_paint`.
- **Goldens first.** Before anything moves, the screens of the menu, slash, mention and modal test modules are witnessed into `golden/menus`, and pixel goldens are recorded for the desktop's menu card.

## Batch 11: close-out

Branch: `git_start_task("zui batch 11 close-out")`. If it grows too large, it splits into 11a (marks and thumb) and 11b (deletions, docs and goldens), as batches 4 and 5 did.

- **The marks.** The button marks (`Button::mark`, `icon_button_mark`, `text_button_mark`, `clear_button_marks`), `ICON_MARK` and `SHIMMER_MARK` go. The terminal hands the desktop per-row regions instead, as `ContentRun` does for `CONTENT_MARK`. They are collected once, where the frame's runs are, and carried on each path the cells take: the live frame, a fold's or glide's prior frame, the popups lifted off it, and a panel list's own buffer. The desktop brush (`paint/brush/mod.rs`, `buttons.rs`) then reads the regions instead of underline colours. The exact carrier is settled at the start of the batch and recorded as a decision in `design.md`.
- **The popup thumb.** `chrome::view::thumb`'s arithmetic moves to `aura_ui_widgets::zui_look`, so `popup.rs`, `modal/mod.rs` and the chrome all draw the same thumb through `cell_lines`, and ratatui's `Scrollbar` disappears from the UI.
- **Superseded code.** `aura_ui::design`'s motion (`FoldMotion`, `fold_progress` and their wrappers) and `aura_ui_widgets::design` or `animation` code that zui's tokens, `Transition`, `Presence` or `Expand` have replaced is deleted wherever its callers can use zui's. Anything a desktop pixel or quad test still pins is kept, and the reason is written down.
- **Docs.** `docs/design-system.md` (1286 lines) is rewritten around zui: tokens, classes and the aura theme, components and where each one lives, motion, the two backends, and the `zui_only` rule. `design.md` §7 is marked done.
- **The allowlist is empty.** `LEFT` becomes `&[]` and the test keeps guarding.
- **Goldens trimmed** (about 9.2 MB today). The rule:
  - Keep every named golden, the ones a test checks by name: `chrome` and `primitives`. Each pins one component in one state, and nothing else asserts its look.
  - Witnessed screens were the migration's safety net. Keep one per distinct view, listed by exact test name, and drop screens whose symbols repeat another kept screen.
  - Delete everything else, and remove the module-prefix watching from `WATCHED`.
  - The rule goes into the `golden_tests.rs` doc comment and `design.md`.

## Checks for every batch

Each batch runs, from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`, plus `-p aura-ui` when it was touched
- `bash scripts/check_file_size.sh`

Batch 8 also runs `cargo fmt` and `cargo test` in `repos/zui`. If my budget runs low, I stop at a batch boundary and report exactly what is left.
