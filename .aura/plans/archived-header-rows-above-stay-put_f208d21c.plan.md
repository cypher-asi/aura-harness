---
name: 'Archived header: rows above stay put'
overview: 'Stop the rows above MEMBERS'' ARCHIVED header from moving when it opens or closes. Two causes: the desktop rescales every row of a two-line list when headings come or go below them, and the terminal-side MEMBERS scroll chases a hidden archived highlight. Fix both, test both, ship.'
created_at: 2026-12-05T04:11:21Z
author: d518590ee11e70a5d6b3f0d6ee2e03b9df290227f0d53fd377eefbcffbd7aa68
model: claude/claude-opus-5-5
machine: aura-rus447-d518
todos:
- id: start
  content: git_start_task; message RUS442 and RUS443 about ListBand/RowPitch change
  status: pending
- id: desktop-test
  content: Write desktop archived_holds_still test (1/3/30 archived) and confirm it fails
  status: pending
- id: keeps-pitch
  content: Add ListBand::keeps_pitch, set it in list_items and list_items_headed, update docs
  status: pending
- id: row-pitch
  content: 'RowPitch: scale from lead-only heads when keeps_pitch; drawn_bottom() used by pinned_top, row_at, drawn_end'
  status: pending
- id: pitch-unit-test
  content: Unit test in paint/bands/tests/heights.rs for keeps_pitch bands
  status: pending
- id: scroll-hold
  content: App::toggle_channel_section holds MEMBERS scroll; use it in click and test helper
  status: pending
- id: terminal-test
  content: 'Terminal test: header click with hidden archived highlight leaves scroll at 0'
  status: pending
- id: verify
  content: fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Archived header: rows above stay put

Stop the rows above MEMBERS' ARCHIVED header from moving when it opens or closes. Two causes: the desktop rescales every row of a two-line list when headings come or go below them, and the terminal-side MEMBERS scroll chases a hidden archived highlight. Fix both, test both, ship.

## Todos

- [ ] git_start_task; message RUS442 and RUS443 about ListBand/RowPitch change
- [ ] Write desktop archived_holds_still test (1/3/30 archived) and confirm it fails
- [ ] Add ListBand::keeps_pitch, set it in list_items and list_items_headed, update docs
- [ ] RowPitch: scale from lead-only heads when keeps_pitch; drawn_bottom() used by pinned_top, row_at, drawn_end
- [ ] Unit test in paint/bands/tests/heights.rs for keeps_pitch bands
- [ ] App::toggle_channel_section holds MEMBERS scroll; use it in click and test helper
- [ ] Terminal test: header click with hidden archived highlight leaves scroll at 0
- [ ] fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## What actually moves

The only list with an ARCHIVED header that opens a list of archived items is a channel's MEMBERS (`renderer/channel_archive.rs`, `app/apps/channels/archive.rs`). I also checked the ARCHIVE app's day headings, INFO's sections and the swarm canvas. None of them has this header, and their single-line rows can't hit the pixel cause below. The scroll bar sits on the panel's border and takes no column, so it is not the cause itself. It shows up at the same moment as the two real causes.

**Cause 1, the desktop (the visible jump).** At the desktop's pitch a two-line list's rows are 23 px per line and a heading is 27 px. `RowPitch::of` in `crates/surface/aura-desktop/src/paint/bands/pitch.rs` scales every drawn row by one factor so the rows fill the band exactly. That factor comes from the headings among the drawn rows (`span / nominal(shown)`). Opening ARCHIVED adds day headings (one per day; a long list adds many), so `nominal` grows, the factor shrinks, and every row from ACTIVE down is painted a little higher. Closing it puts them back. The changelog fragment for the fold motion (`animated-expand-collapse-for-every-rus353.md`) already says rows "change height as headings come or go"; that work made the move smooth but did not stop it. TASKS and HISTORY day headings have the same flaw, and this fix covers them too.

**Cause 2, the scroll (both front ends).** `sync_channel_members_scroll` (`app/apps/channels/side.rs`) keeps the highlighted member in view every frame. With an archived member highlighted (its chat was opened), closing ARCHIVED hides it, so `position(..).unwrap_or(0)` treats the highlight as row 0 and the list jumps to the top. Opening ARCHIVED again scrolls the list down to that member. Either way the rows above the header move.

## Fix 1: a panel list keeps its pitch

Add `pub keeps_pitch: bool` to `ListBand` (`crates/ui/aura-ui-terminal/src/app/list_bands.rs`). It is false from `ListBand::new`, so drawer bands, flat bands and the existing hand-built test bands stay as they are. `list_items` and `list_items_headed`, the bands of panel lists, set it to true. Update the module's invariants doc to match.

In `pitch.rs`, a band that keeps its pitch works out its scale as though every drawn row under a heading on row 0 were an item's line. Only that first row's heading, the lead, counts, using the slice `band.heads.get(..lead)`. The real heads are then put back for placing rows. A row's top then depends only on the rows above it, so nothing above a header moves when rows below it change. The headings' extra pixels (about 4 px each) run off the band's foot, where the existing clip in `bands.rs` already cuts them. When the list fits, that space is blank rows. When it scrolls, the last row is partly cut, the way a scrolled list's last row usually is.

The pixel code needs one more piece:
- `RowPitch` gets a `drawn_bottom()`. It is `top(shown)`, capped at the band's foot (or at the top of the pinned row) only for a band that keeps its pitch. Every other band keeps its pixels exactly.
- `pinned_top`, `row_at` in `pitch.rs`, and `drawn_end` in `bands/rows.rs` use `drawn_bottom()` instead of `top(shown)`. That way the row under the band, a pinned row and the pointer never go past the band's foot.
- Update the docs in `pitch.rs` and `bands.rs`, and any line in `docs/` that promises rows fill exactly. Single-line lists don't change, because there a heading is as tall as a row.

## Fix 2: a header click holds MEMBERS' scroll

Add `App::toggle_channel_section(index)` in `app/apps/channels/archive.rs`. It calls `channels.toggle_section(index)`, then `self.panels.wheel.detach(WheelList::ChannelMembers)`, so the list stays where it is (clamped to its length) until the highlight moves, as it already does after a wheel scroll. `click_channel_member` in `side.rs` and the test helper `toggle_members_section` both call it. The same goes for ACTIVE and day headings, since they share `toggle_section`.

## Tests

- **Desktop, new file `shell/pointer/tests/archived_holds_still.rs`**, registered in `tests/mod.rs`. It reuses `channel_stage` and `channel` from `fold_motion.rs`, and makes its `painted` probe `pub(super)`. The test is table-driven over 1, 3 and 30 archived members (fits, fits, overflows with a scroll bar). It reads the painted glyph tops of the side panel, clicks ARCHIVED, and once `FOLD` is over checks that the first tops (ACTIVE, m1, m2, ARCHIVED) are identical. It closes ARCHIVED and checks again. The test must fail before Fix 1; I check this by running it first.
- **Desktop unit test in `paint/bands/tests/heights.rs`**: a band that keeps its pitch, with a heading added lower down, keeps the tops of the rows above. Its drawn end stops at the foot.
- **Terminal, in `app/tests/channel_member_archive.rs`**: twelve archived members and an archived member highlighted while ARCHIVED is closed. A click on the header opens it and `sync_channel_members_scroll` still returns 0; a second click closes it and it still returns 0. Without Fix 2 the first check scrolls down to the member.
- Run the existing `fold_motion`, `side_folds`, `list_folds`, `taller_rows`, snapshot `panel_items`, `list_bands` and `list_padding` tests. If one asserted that the band fills exactly, update it so the band keeps its pitch.

## Coordination and shipping

`ListBand` and the band pitch are shared list code. Before editing, message RUS442 (the to-do drawer is a `dock_band`; it is unchanged because it doesn't keep its pitch, unless they move it to `list_items`) and RUS443 (chat scrolling doesn't touch bands; this is only a heads-up). Then run, from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Add `repos/aura-harness/changelog.d/<branch>.md` (Fixed), then `git_ship`.

## Decisions

- The bottom of a scrolling two-line list may be cut by a few pixels per heading on screen. Moving every row each time a heading comes or goes is the alternative. A list that fits loses only blank space.
- Fix 1 applies to every panel list band, not only MEMBERS. TASKS and HISTORY day headings had the same shift. Drawer bands are left alone.
- After a header click, MEMBERS stays put rather than scrolling to a highlight that the click hid or showed.
