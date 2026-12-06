---
name: Collapsibles animate when the list runs past its panel
overview: Fix the shared fold painter so a section's rows always open or close smoothly, including when the list is longer than its panel. Today, if both the old and new frame have their own rows under the fold, one set is dropped in a single frame.
created_at: 2026-12-05T20:29:01Z
author: 50ad1263e8ca1dda1536f29ba919e0036b29028460fba0ca98bc63319156f1c0
model: claude/claude-opus-5-5
machine: aura-rus481-50ad
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: split
  content: Split paint/fold.rs into fold/mod.rs + fold/morph.rs and move fold_tests.rs to fold/tests/mod.rs, no behaviour change
  status: pending
- id: repro
  content: 'Add failing tests: paint/fold/tests/both_sides.rs and shell/pointer/tests/overflow_folds.rs; confirm they fail'
  status: pending
- id: direction
  content: Add opens to paint::Fold and ListFold; derive it in turn.rs from FoldExtent rank or the flipped arrow, else infer in build
  status: pending
- id: fill-both
  content: Draw both frames' rows in a two-sided gap in Morph::fill_gap, stacked around a moving boundary
  status: pending
- id: docs
  content: Update paint/fold module docs, COLLAPSIBLES.md and add the changelog.d entry
  status: pending
- id: gates
  content: Run fmt check, clippy -D warnings, cargo test -p aura-desktop and check_file_size.sh; fix fallout
  status: pending
- id: ship
  content: git_ship and report the root cause and panels checked to COO2
  status: pending
---

# Collapsibles animate when the list runs past its panel

Fix the shared fold painter so a section's rows always open or close smoothly, including when the list is longer than its panel. Today, if both the old and new frame have their own rows under the fold, one set is dropped in a single frame.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Split paint/fold.rs into fold/mod.rs + fold/morph.rs and move fold_tests.rs to fold/tests/mod.rs, no behaviour change
- [ ] Add failing tests: paint/fold/tests/both_sides.rs and shell/pointer/tests/overflow_folds.rs; confirm they fail
- [ ] Add opens to paint::Fold and ListFold; derive it in turn.rs from FoldExtent rank or the flipped arrow, else infer in build
- [ ] Draw both frames' rows in a two-sided gap in Morph::fill_gap, stacked around a moving boundary
- [ ] Update paint/fold module docs, COLLAPSIBLES.md and add the changelog.d entry
- [ ] Run fmt check, clippy -D warnings, cargo test -p aura-desktop and check_file_size.sh; fix fallout
- [ ] git_ship and report the root cause and panels checked to COO2

<!-- end of generated header: edit below -->

## Root cause

Every grid and side-panel collapsible animates through one painter, `paint::fold::apply` in `crates/surface/aura-desktop/src/paint/fold.rs`. It lines up the rows before the click with the rows after it, and fills each gap between matched rows (`Morph::fill_gap`) with **one** frame's rows: the old rows shrinking, or the new rows growing. When both frames have painted rows in the same gap, it picks one and never draws the other: `draw_now = !ink_then || (ink_now && rows_now.len() >= rows_then.len())`.

That case is common whenever the list is longer than its panel, as MEMBERS is in a busy channel. Take ACTIVE closing over many members. Before the click, the members fill the panel down to its bottom border, so ARCHIVED is off screen. After it, ARCHIVED and whatever follows come up under ACTIVE. No row under the fold is in both frames, so the gap runs to the panel's bottom with the same number of rows on each side. That tie picks the new frame. The members vanish and ARCHIVED appears in one frame, while the chevron still turns. Opening does the mirror: the row under the section, such as ARCHIVED, disappears in one frame.

The problem comes and goes because it depends on the list's length against the panel's height, its scroll position, and members joining or leaving. A short list leaves a blank row or ARCHIVED visible in both frames. That row becomes the lower match and the gap animates correctly. The existing tests only use short lists, or lists with nothing below the section (ARCHIVED with 30 members), so they never hit this case.

## The fix: draw both sides of a two-sided gap

When a gap under a matched row has painted rows from both frames, both sets are drawn, stacked, with a boundary moving through the gap on the fold motion:

- **Opening:** the new frame's rows are the section's content. They show under the fold, cut at the boundary. The old frame's rows are what came after, pushed down so they start at the boundary and cut at the gap's bottom. The bottom is the lower matched row, or the panel's last row when there is none. The boundary moves from the gap's top to its bottom.
- **Closing:** the old frame's rows are the content, cut at the boundary. The new frame's rows rise from below and start at the boundary. The boundary moves from the bottom back up to the top.

At the click the frame matches what was on screen exactly. At the end it matches the new frame. A fold turned back mid-way mirrors itself, because the new fold has the opposite direction and starts from the progress the old one reached. Gaps with ink on only one side keep today's behaviour. So does the gap above the first matched row, where the chat's lists grow upward.

The painter needs the fold's direction, because the two cases look the same row by row. It goes on `paint::Fold` as a new `opens: bool` field:

- In `shell/pointer/turn.rs`, `changed_control` also reports whether the recorded `FoldExtent` grew. A small private rank sets the order: Folded < Open < Expanded < Maximized. So `+N more` and maximize open, and `less`, `Show less` and restore close.
- `follow_press` takes the direction from the changed control, or else from the flipped arrow. It passes the direction to `ListFold::build`.
- `ListFold` in `shell/pointer/fold/mod.rs` stores it and hands it to `Fold` in `view`. Some presses have neither a control nor an arrow, such as a spinner standing in for the marker. For those, `build` infers the direction with a small helper: the list opened if the new frame has more non-blank rows in the moving region than the old one.

## Keeping files under 500 lines

`paint/fold.rs` is 476 lines and `paint/fold_tests.rs` is 442, so the change splits them:

- `paint/fold.rs` becomes `paint/fold/mod.rs`.
- `Morph`, `fill_gap` and the new two-sided fill move to `paint/fold/morph.rs`, with `pub(super)` where `apply` needs them.
- `paint/fold_tests.rs` moves to `paint/fold/tests/mod.rs`, which drops the `#[path]` attribute.
- New painter tests go in `paint/fold/tests/both_sides.rs`, reusing the parent's helpers (`lines`, `going`, `paint`, `fills`, `fold_of`). `fold_of` sets `opens: true`.

Each function stays under clippy's 50-line limit, so the two-sided fill is its own function.

## Tests that reproduce the snap

Write these first and confirm they fail on the current code before applying the fix.

- **Painter unit tests** (`paint/fold/tests/both_sides.rs`), on the 4-row buffer. In the closing case, a green line with three blue child rows becomes the line with one red row. At the click the blue rows sit where they were and no red is painted. Today red is painted and blue is gone. Halfway, about 1.5 blue rows remain and red sits right under them. At the end only red remains, under the line. The opening case is the mirror. There is also a bounded case, where a lower matched row exists and both sides are inked.
- **Desktop test** in a new `shell/pointer/tests/overflow_folds.rs`, registered in `tests/mod.rs`. It builds a channel with 30 active members and 3 archived, enough that ACTIVE runs past the MEMBERS panel. It reuses `fold_motion`'s `channel_stage`, `pane_area`, `label_cell` and `fold_at`, making `channel` or a new builder take an active count. It folds ACTIVE and opens it again, each passing `Seen::assert_smooth`. A second case opens ARCHIVED with 30 archived members, then folds ACTIVE. If the desktop test does not fail before the fix, adjust the counts until it does. The painter tests are the hard reproduction.

## Panels covered

All grid and hosted-list collapsibles share this painter, so one fix covers all of them:

- **Right panel:** MEMBERS (ACTIVE, ARCHIVED, archived days, members with subagents), INFO, QUEUE days, TASKS, HISTORY, REPO, SANDBOX.
- **Left panel:** CHANNELS, PROJECTS, ARCHIVE, BENCH.
- **Chat column:** the to-do and queue drawers, the chat's lists, LOG and Time.

The native chat's step groups, inbox messages and plan cards fold whole blocks of known height (`chat/fold.rs`), not matched rows, so this does not affect them. Frame pacing and the fold clock are unchanged.

## Docs and gates

- Update the module docs of `paint/fold` and the list in `crates/ui/aura-ui-terminal/COLLAPSIBLES.md` (the motion paragraph and the Tests section).
- Add `repos/aura-harness/changelog.d/collapsible-sections-snap-instead-of-ani-rus481.md`.
- From `repos/aura-harness`, run:
  - `cargo fmt --all -- --check`
  - `cargo clippy -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-desktop` (the fold, pointer and snapshot tests in particular)
  - `bash scripts/check_file_size.sh`
- If an existing test (for example `history_folds`, `fold_motion`'s drawer cases or `drawer_push`) pinned the old drop-one-side behaviour, update its expectation to the two-sided motion and say so in the report.
- Then ship through the merge queue.

## Decisions

- **Draw both sides instead of changing which side wins.** Any rule that keeps one side's rows still makes the other side snap.
- **Pass the direction explicitly.** It comes from the recorded control or the flipped arrow, and a row-count guess is used only when neither exists.
- **Leave the head gap alone.** The case above the first matched row, used when the chat's lists grow upward, keeps today's rule to keep this change focused.
