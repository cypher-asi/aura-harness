---
name: Land zui batches 8 and 11
overview: Land RUS560's batch 8 (menus and dialogs on zui) and batch 11 (close-out) on main through my own branch, resolving the known conflicts with q1265 and q1278 as they appear, then confirm design.md's claims and audit what in the UI still paints outside zui.
created_at: 2026-12-06T04:49:40Z
author: 8bd939c923c91037bfb193e7af14c93ddc13e1adf802f9324099bca6c9b401d6
model: claude/claude-opus-5-5
machine: aura-rus587-8bd9
todos:
- id: sync
  content: Fetch, see which of q1265/q1272/q1278/q1283 are on main, merge main and batch 11 into my branch
  status: pending
- id: conflicts
  content: Resolve q1265 (layout.rs, pointer tests) and q1278 (no-renames, keep deletions) conflicts if present
  status: pending
- id: goldens
  content: Run golden tests; re-record any broken ones on old code merged with main, then trim
  status: pending
- id: design-md
  content: Make design.md's batch 8 landing line true
  status: pending
- id: audit
  content: Grep for cell/quad writes the zui_only scan misses and list what is not on zui
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size check, tests for touched crates
  status: pending
- id: ship
  content: Changelog entry and git_ship; re-merge and re-ship until both batches are on main
  status: pending
---

# Land zui batches 8 and 11

Land RUS560's batch 8 (menus and dialogs on zui) and batch 11 (close-out) on main through my own branch, resolving the known conflicts with q1265 and q1278 as they appear, then confirm design.md's claims and audit what in the UI still paints outside zui.

## Todos

- [ ] Fetch, see which of q1265/q1272/q1278/q1283 are on main, merge main and batch 11 into my branch
- [ ] Resolve q1265 (layout.rs, pointer tests) and q1278 (no-renames, keep deletions) conflicts if present
- [ ] Run golden tests; re-record any broken ones on old code merged with main, then trim
- [ ] Make design.md's batch 8 landing line true
- [ ] Grep for cell/quad writes the zui_only scan misses and list what is not on zui
- [ ] fmt, clippy -D warnings, file-size check, tests for touched crates
- [ ] Changelog entry and git_ship; re-merge and re-ship until both batches are on main

<!-- end of generated header: edit below -->

## Where things stand

Main is at `f67601021a` (q1258) and has not moved since RUS560 shipped. Four entries touch this work and none is on main yet:

- q1265, RUS553's `left-panel-context-menu-at-the-pointer-2`, is 36 commits behind main and already conflicts with main itself in `menu/layout.rs` (q1254 put the menu's width through zui's `laid_width`; q1265 adds `place_hosted_menu`, `card_rows` and `natural_inner`). Against batch 11 it also conflicts in `shell/pointer/tests/mod.rs` (both add one `mod` line).
- q1272, batch 8 (`aura/zui-finish-batches-8-and-11-rus560`), merges cleanly with main today.
- q1278, RUS574's inline-code branch, is level with main. Against batch 11 the only conflicts are rename-detection artefacts: q1278 edits three `side_views/renderer.plan_doc.*` goldens that batch 11 deletes, and git pairs them with new `golden/menus/*` files. Merging with renames off turns these into plain modify/delete conflicts.
- q1283, batch 11 (`aura/zui-batch-11-close-out-rus560`), contains batch 8 and main and merges cleanly today.

I can't push RUS560's branches, so I land the batches through my own branch, `aura/zui-land-batches-8-and-11-rus587`: main merged with batch 11, plus any conflict fixes and the doc correction. If q1272 and q1283 land on their own first, my merge of main picks them up and my entry carries only the doc and audit changes. If they fail, my entry lands them. Either way I don't touch the queue order.

## Building the branch

- Fetch, note which of q1265, q1272, q1278 and q1283 are on main, and merge `origin/main` and then `origin/aura/zui-batch-11-close-out-rus560` into my branch.
- If q1265 is on main: resolve `menu/layout.rs` by keeping batch 8's zui-laid width (`laid_width` over `widest_inner`) and q1265's hosted placement (`place_hosted_menu`, `card_rows`, `place`), and `shell/pointer/tests/mod.rs` by keeping both `mod` lines.
- If q1278 is on main: merge with `-X no-renames`, keep every batch 11 deletion, and take q1278's version of any golden the trim keeps. Then `cargo test -p aura-ui-terminal --lib` must pass, which fails if an extra golden comes back (`the_witnessed_goldens_keep_one_screen_per_module`).
- If a whole-screen cell golden or a menu card pixel golden breaks because main's content changed, re-record it on the old code merged with main: check out RUS560's recording commit `2a208f3862` in a scratch worktree, merge main, run the golden tests with `AURA_UPDATE_GOLDENS=1`, copy those goldens over, and check the new code against them. Apply `AURA_TRIM_GOLDENS=1` afterwards so only the witnessed screen per module stays. Never accept the new code's output directly.

## design.md and the audit

`repos/zui/docs/design.md` says "Batch 8 landed (q1272)". If q1272 is on main when I finish, it stays. If batch 8 lands through my entry instead, I change the line to say it landed with batch 11 through my branch.

The `zui_only` test (`aura-desktop/tests/it/zui_only`) already enforces an empty allowlist for `aura-desktop`, `aura-ui`, `aura-ui-terminal` and `aura-ui-widgets`, and nothing outside those crates paints (`aura-app`, `aura-cli` and `aura-node` only mention ratatui in docs). Its scan misses cell restyling, though: `buffer.set_style` in `aura-ui-terminal/src/app/selection.rs`, `cell.set_style` in `aura-desktop/src/paint/panels.rs` and `paint/text_slide.rs`, and direct `buffer[(x, y)]` writes such as in `canvas/viewport.rs`. I will grep for these and for other writes the scan does not catch (`set_fg`, `set_bg`, indexed cell writes), and list each one in the report with what it does. Moving them is a migration of its own, so I list rather than move unless a piece is a one-line swap onto an existing zui path. I will also list the backend exemptions that are app pieces rather than backend (the lightbox picture, overview thumbnails and scene, chat thumbnails).

## Checks and shipping

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-ui -p aura-desktop --all-targets -- -D warnings`, `cargo test` for those four crates (including `aura-desktop --test it zui_only::`), and `bash scripts/check_file_size.sh`. In `repos/zui`: `cargo test` and clippy if its code changed. Add `repos/aura-harness/changelog.d/zui-land-batches-8-and-11-rus587.md` (and one in `repos/zui/changelog.d/` if design.md changes), then `git_ship`.

After shipping I fetch main until both batches are on it. If an entry landing ahead makes my entry conflict or a golden break, I merge main again, resolve by the rules above and ship again.
