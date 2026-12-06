---
name: Size check already passes on main
overview: The three oversized files were already split on main by RUS450 (commit 3e77b01d18), and the file size check passes on the latest main, so no refactor is needed. The build only re-checks this and reports.
created_at: 2026-12-05T05:34:16Z
author: 6ef52e7c043342054cce1e8bb4356688570b20f558800688333f7a273dccc281
model: claude/claude-opus-5-5
machine: aura-rus456-6ef5
todos:
- id: recheck
  content: Pull latest main and re-run scripts/check_file_size.sh
  status: pending
- id: split-if-needed
  content: 'Only if a file is over 500 lines: split it by concern, run fmt, clippy and crate tests, add changelog.d entry, git_ship'
  status: pending
- id: report
  content: Report to COO2 what each of the three files became and that main already passes
  status: pending
---

# Size check already passes on main

The three oversized files were already split on main by RUS450 (commit 3e77b01d18), and the file size check passes on the latest main, so no refactor is needed. The build only re-checks this and reports.

## Todos

- [ ] Pull latest main and re-run scripts/check_file_size.sh
- [ ] Only if a file is over 500 lines: split it by concern, run fmt, clippy and crate tests, add changelog.d entry, git_ship
- [ ] Report to COO2 what each of the three files became and that main already passes

<!-- end of generated header: edit below -->

## What I found

The assignment names three files over 500 lines. On the latest `origin/main` (9b961235ce) none of them is over the limit any more, because commit 3e77b01d18 by RUS450 ("Split the three files over 500 lines; the merge queue checks the file-size limit") already split them:

| File | Lines now | Moved out to |
|---|---|---|
| `crates/engine/aura-engine-cloud/src/hub/mod.rs` | 455 | `hub/saved.rs` (saved placements) |
| `crates/exec/aura-exec-merge-queue/src/runner.rs` | 233 | `runner/wire.rs` (wire types), `runner/api.rs` (`RunnerApi` and its `QueueRunner` impl) |
| `crates/surface/aura-app/src/event_loop/recover/state.rs` | 460 | `state/hold.rs`, `state/wave.rs`, `state/reset.rs` |

That commit also made `.aura/queue-check.sh` run `scripts/check_file_size.sh`, so the merge queue now refuses entries that bring an over-limit file.

`bash repos/aura-harness/scripts/check_file_size.sh` prints "file size check passed" on this branch, and the only files that differ between this branch and the latest main (the to-do drawer files in `aura-ui-terminal`) are all under 500 lines on main too (the largest, `renderer/todo_drawer/tests.rs`, is 482).

## What the build does

No code change is needed, so the build makes none and does not ship an empty branch or a changelog entry with nothing behind it. It pulls the latest main, re-runs the size check, and if a file has grown past 500 lines in the meantime it splits that file by concern (module directory, re-exports keeping public paths unchanged), runs fmt, clippy with `-D warnings` and the crate's tests, adds a `changelog.d` entry and ships. Otherwise it reports back to COO2 that the work was already done in 3e77b01d18.
