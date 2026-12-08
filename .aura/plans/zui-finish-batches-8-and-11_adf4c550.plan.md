---
name: 'zui: finish batches 8 and 11'
overview: Land batch 8 (menus and modals) on top of RUS531's part 1, then batch 11 (the close-out). At the end the zui_only allowlist is empty, the cell marks are gone from the desktop, the superseded design and motion code is deleted, design-system.md is rewritten, and the goldens are trimmed by a recorded rule.
created_at: 2026-12-06T03:22:57Z
author: cd805f0181c50a6dcf13df12ada8236a76aa3da10be27d7876e3d850c77c0128
model: claude/claude-opus-5-5
machine: aura-rus560-cd80
todos:
- id: b8-base
  content: Merge RUS531's part-1 branch and origin/main into this branch
  status: pending
- id: b8-goldens
  content: Record menu/modal cell goldens and the desktop menu-card pixel goldens on the old code; commit
  status: pending
- id: b8-bridge
  content: Add zui_look frame::draw_titled and cell_lines::ground with tests
  status: pending
- id: b8-widgets
  content: Move menu/mod.rs, menu/look.rs, modal/mod.rs, modal/backdrop.rs, popup_block onto the bridge
  status: pending
- id: b8-terminal
  content: Move slash_menu, mention_menu, modals/context, modals/image
  status: pending
- id: b8-desktop
  content: Move paint/menu_card.rs onto zui_paint rgba boxes
  status: pending
- id: b8-ship
  content: Shrink allowlist, design.md and changelogs, run gates, git_ship, wait for batch 8 to land
  status: pending
- id: b11-thumb
  content: Shared scrollbar thumb component for chrome, popup and modal
  status: pending
- id: b11-marks
  content: Replace ICON_MARK and SHIMMER_MARK with collected regions on every path
  status: pending
- id: b11-motion
  content: Delete FoldMotion, fold_progress, jump_flash_strength and other code zui replaced
  status: pending
- id: b11-goldens
  content: Trim goldens to one per watched module and enforce the rule in code
  status: pending
- id: b11-docs
  content: Rewrite docs/design-system.md and record batch 11 in design.md
  status: pending
- id: b11-ship
  content: Empty the allowlist, run gates, git_ship batch 11 and report
  status: pending
---

# zui: finish batches 8 and 11

Land batch 8 (menus and modals) on top of RUS531's part 1, then batch 11 (the close-out). At the end the zui_only allowlist is empty, the cell marks are gone from the desktop, the superseded design and motion code is deleted, design-system.md is rewritten, and the goldens are trimmed by a recorded rule.

## Todos

- [ ] Merge RUS531's part-1 branch and origin/main into this branch
- [ ] Record menu/modal cell goldens and the desktop menu-card pixel goldens on the old code; commit
- [ ] Add zui_look frame::draw_titled and cell_lines::ground with tests
- [ ] Move menu/mod.rs, menu/look.rs, modal/mod.rs, modal/backdrop.rs, popup_block onto the bridge
- [ ] Move slash_menu, mention_menu, modals/context, modals/image
- [ ] Move paint/menu_card.rs onto zui_paint rgba boxes
- [ ] Shrink allowlist, design.md and changelogs, run gates, git_ship, wait for batch 8 to land
- [ ] Shared scrollbar thumb component for chrome, popup and modal
- [ ] Replace ICON_MARK and SHIMMER_MARK with collected regions on every path
- [ ] Delete FoldMotion, fold_progress, jump_flash_strength and other code zui replaced
- [ ] Trim goldens to one per watched module and enforce the rule in code
- [ ] Rewrite docs/design-system.md and record batch 11 in design.md
- [ ] Empty the allowlist, run gates, git_ship batch 11 and report

<!-- end of generated header: edit below -->

## Where things stand

Main has batches 0 to 7, 9 and 10. Batch 8 part 1 (RUS531, `origin/aura/zui-batch-8-menus-modals-rus531`, head `1332325`) is not in main yet. It adds a minimum width to zui, and the menu's box width is now laid out by zui (`menu/layout.rs`, `laid_width`). RUS538's integrations page (q1242) is already in main.

The check is `aura-desktop/tests/it/zui_only`. It scans the UI sources for painting calls and fails on any painting file outside the backend that is not on `allowlist.rs`. Ten files are still listed:

| File | Batch | Why it paints today |
|---|---|---|
| `aura-desktop/src/paint/menu_card.rs` | 8 | `Quad::solid` for the card, its border and the lit band |
| `aura-ui-widgets/.../menu/mod.rs` | 8 | `render_widget(Clear/Paragraph)`, `cell_mut` for the full-bleed highlight |
| `aura-ui-widgets/.../menu/look.rs` | 8 | calls its own `fill(theme)`, and `frame()` builds a ratatui `Block` |
| `aura-ui-widgets/.../modal/mod.rs` | 8 | `Block`, `Paragraph`, `set_span` and a ratatui `Scrollbar` |
| `aura-ui-widgets/.../modal/backdrop.rs` | 8 | `cell_mut` reset plus a background |
| `aura-ui-terminal/.../slash_menu.rs`, `mention_menu.rs` | 8 | `render_widget(Clear)` and a `Paragraph` in `popup_block` |
| `aura-ui-terminal/.../modals/context.rs` | 8 | a false positive: its private `fn fill(info, …)` |
| `aura-ui-terminal/.../modals/image.rs` | 8 | `set_line`, `Paragraph`/`Widget::render` |
| `aura-ui-widgets/.../popup.rs` | 11 | the ratatui `Scrollbar` thumb |

`modals/image.rs` is still on the allowlist in main, under batch 8, so the check already covers it. It moves with the rest of batch 8.

## How the moves are done

The terminal pieces move the way batches 5b, 9 and 10 did. They draw through the zui bridge in `aura_ui_widgets::zui_look`: `frame::draw_box`, `lines::draw` and `draw_styled`, and `cell_lines::{write, paragraph}`. These turn display lists into cells, so the cells come out as they were. Two small bridge pieces are added and tested against what ratatui drew:

- `frame::draw_titled`: a box with a title at the left end of its top border, optional text at the right end of the top border (the modal's meta) and of the bottom border (a menu's key hint), placed as ratatui's `Block` titles were.
- `cell_lines::ground(buf, area, style)`: lays a look over cells and keeps their symbols. It is used for the menu's full-bleed highlight over the frame's side cells and for the modal's fill.

The desktop card moves onto `zui_paint::rgba_box`/`rgba_quads`, the display-list box from batch 10. Its geometry and hit-testing (`MenuFrame`, `menu_frames`, `menu_cell_at`) stay as they are.

**Decision:** the menus and modals keep their current module layout. The kit `menu` and `modal` components are not swapped in wholesale, because their nodes don't reproduce the terminal's cells exactly. The goldens decide what counts as the same.

RUS511's spacing (`look::PAD`, `MARK_GAP`, `MIN_WIDTH`, `TIGHT_*`, `fit.rs`) and the tests in `menu/tests.rs` are not touched.

## Batch 8, step by step

1. **Take over part 1.** Merge `origin/aura/zui-batch-8-menus-modals-rus531` into this branch, then `origin/main`. If RUS531's entry has failed in the queue, fix it here; it then lands with this branch.
2. **Record goldens on the code before anything moves.**
   - Terminal: add `WATCHED` entries in `aura-ui-terminal/src/golden_tests.rs` under a new folder `menus`. Cover the test modules that open menus and dialogs: `renderer::modals`, `renderer::tests::modals`, `renderer::tests::member_card_modal`, `app::tests::modals`, `form_modal`, `model_selector`, `channel_menu`, `agent_menu`, `dock_row_menu`, `chat_text_menu`, `slash_commands`, `channel_form`, `channel_mentions` and `approvals_and_mentions`, plus any other module that turns out to draw these files. Run `cargo test -p aura-ui-terminal` once so the missing goldens get written.
   - Desktop: add `paint/menu_card` golden tests in `shell/pointer/tests/menu_golden.rs`, using the `stage()` harness that `menus.rs` uses. Add a `golden::check_crop` helper that checks only the card's pixels plus a small margin, so the clock and other panes stay out of the picture. Record four cases: a menu at rest, a row lit under the pointer, a submenu open, and a disabled row. Bless with `AURA_DESKTOP_BLESS=1`.
   - Commit the recordings by themselves, before the move.
3. **Move the widgets** (`aura-ui-widgets`):
   - `menu/look.rs`: delete `frame()`, rename `fill` to `card_ground`, and keep `row_style`, `highlight` and every size.
   - `menu/mod.rs`: `render_menu` draws the popup card (`popup::draw_card`, made `pub(crate)`), then lights the selected row across the frame with `cell_lines::ground`, then draws the lines with `lines::draw`.
   - `modal/backdrop.rs`: a covering box in the background colour, symbols and modifiers cleared as before.
   - `modal/mod.rs`: the frame and titles go through `draw_titled`, the body and status through `lines::draw`, and the close button through `cell_lines::write` of its spans. The scrollbar stays the ratatui one until batch 11 but moves to `modal/scroll.rs`, so `modal/mod.rs` stops painting. `modal/scroll.rs` stays on the allowlist under batch 11. If `modal/mod.rs` gets near 500 lines, split it into `modal/frame.rs` and `modal/body.rs`.
   - `modal/parts.rs`: `popup_block` (a ratatui `Block`) becomes `draw_popup_menu(buf, area, title, hint, lines, theme)` on `draw_titled`.
4. **Move the terminal** (`aura-ui-terminal`). `slash_menu.rs` and `mention_menu.rs` call `draw_popup_menu`. In `modals/context.rs`, `fill` becomes `add_parts`. In `modals/image.rs`, the footer goes through `cell_lines::write`, the note through `lines::draw` centred, and the picture through `cell_lines::paragraph`.
5. **Move the desktop card.** In `paint/menu_card.rs`, the card's border and fill and the lit band become `zui_paint::rgba_box`/`rgba_quads` items. The radius and border width are unchanged.
6. **Allowlist and doc.** Remove the nine batch-8 entries. `modal/scroll.rs` stays under batch 11, next to `popup.rs`. Add batch 8's status and decisions to `repos/zui/docs/design.md` §7. Add changelog entries in `repos/aura-harness/changelog.d/` and `repos/zui/changelog.d/`, both named `zui-finish-batches-8-and-11-rus560.md`.
7. **Gates, then ship.** In `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `bash scripts/check_file_size.sh` and `bash scripts/check_invariants.sh`. In `repos/zui`, run fmt, clippy and test. Then `git_ship` and watch `origin/main` until the entry lands. If it fails, fix it on this branch and ship again.

## Batch 11, after batch 8 is in main

Start a fresh branch with `git_start_task` ("zui batch 11 close-out"). Four pieces can run side by side. The docs piece goes last.

**Scrollbar thumb.** Move the chrome's thumb math (`chrome/view.rs::thumb`) and its drawing into a widget component, `aura-ui-widgets/src/components/scrollbar.rs`. It places a `scroll-thumb` node (a heavy left line) and an optional `scroll-track` node through zui and paints them with `cells::paint_in`.
- The chrome, the popup (thumb in `muted`, no track) and the modal (track in the border colour, thumb in `foreground`) all use it.
- Delete `modal/scroll.rs`, and remove the ratatui `Scrollbar` from `popup.rs`.
- Each keeps its own colours, so the existing thumb tests and goldens pass unchanged.

**Marks become regions.** Do it once for all three marks, as the 5c decision says. `ContentRun` becomes `CellRun { y, x, width, kind }` with the kinds `Content`, `CentredIcon` and `Shimmer { hi }`.
- One collector in `aura_ui_widgets::zui_look::regions` reads the in-frame tags and clears them. It records a shimmer's highlight from the cell's background and resets the background, as the brush used to.
- The tag constants become `pub(crate)` in `aura-ui-widgets`. `ICON_MARK` and `SHIMMER_MARK` leave the public API of `components` and `animation`.
- Every path that carries content runs carries the regions: the live frame, a fold's or glide's prior frame, lifted popups, and a panel list's own buffer.
- The desktop brush takes `centred` and `sweep` from the row's regions instead of `underline_color`.
- The tests that asserted `underline_color == ICON_MARK` assert the collected region instead.

**Design and motion code.** Delete code that has a zui counterpart, once every caller has moved:
- `aura_ui::design::FoldMotion`, `fold_progress` and `jump_flash_strength` go. Their callers use `zui::motion::Transition<f32>` on `FOLD_MOTION` (turning round with `retarget`) and `zui::motion::Flash::new(FOLD, FOLD_MOTION)`. `fold_motion.rs`, `fold_samples.rs`, `input_slide.rs` and `strip_slide.rs` must pass unchanged.
- `popup_border`'s ratatui `border::Set` goes; only the edge glyphs stay.
- `animation::fade_area` goes where `zui_look::cells::fade` already does the same job.
- Whatever has no zui counterpart stays and is named in the doc.

**Goldens trimmed.** The rule: **each watched test module keeps one witnessed screen, its first test by name.** Named goldens (`chrome`, `primitives`, the desktop PNGs) are kept whole.
- `witness` checks a test only when its golden exists, and writes new ones only under `AURA_UPDATE_GOLDENS=1`.
- A test, `the_witnessed_goldens_keep_one_screen_per_module`, fails on extra files and lists them. `AURA_TRIM_GOLDENS=1` deletes them.
- Measured on main, this takes the terminal goldens from 10.6 MB in 515 files to about 2.9 MB in about 145 files, plus batch 8's `menus` folder.
- The rule is written in `golden_tests.rs`'s module doc, in design.md §7 and in design-system.md.

**Docs, last.** Rewrite `repos/aura-harness/docs/design-system.md` around zui:
- tokens (`aura_ui::zui_look`), the aura theme's rules, kit components and app components;
- the bridge for cells and for pixels, and motion on `MotionSpec`, `Transition`, `Presence` and `Flash`;
- regions instead of marks, the `zui_only` check, and the goldens with their trim rule.

Keep the component reference that is still true and drop the inventory of migrated areas. Record batch 11 in design.md §7.

**Then:** empty the allowlist (`LEFT` is `&[]`), run the same gates and ship.

## What could go wrong

- **Thumb rounding.** The ratatui `Scrollbar` and the chrome's thumb math might round differently. The chrome's math was written to match ratatui, and the popup's tests and the goldens will show any difference.
- **Missed mark paths.** A path that never collects regions would lose centred icons or the shimmer on the desktop. The desktop's `icon_column` and shimmer tests guard this.
- **Batch 8 fails in the queue.** If part 1 or this branch fails, the fix stays on this branch. Batch 11 doesn't start until batch 8 is in main.
