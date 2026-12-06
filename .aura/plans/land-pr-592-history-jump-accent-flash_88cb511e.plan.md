---
name: 'Land PR #592 history jump accent flash'
overview: 'Get RUS422''s history-jump accent flash (PR #592, queue entry q1107) onto main without rebuilding it. Confirm the landing, or fix it on its own branch and ship again if the queue rejects it.'
created_at: 2026-12-05T02:12:05Z
author: 0de045504cab1b93b2f4f9b843826d93236ab53537700b9194f1d88002faa43d
model: claude/claude-opus-5-5
machine: aura-rus436-0de0
todos:
- id: check-landed
  content: 'Check whether q1107 / PR #592 has merged into main'
  status: pending
- id: fix-if-failed
  content: 'If it failed: merge main into the PR branch, keep main, re-apply the flash, fix the failing check'
  status: pending
- id: verify
  content: 'If fixed: run fmt, clippy -D warnings, the file-size check and tests for aura-ui-terminal, aura-desktop and aura-ui'
  status: pending
- id: reship
  content: 'If fixed: git_ship the PR branch and confirm it lands'
  status: pending
- id: report
  content: Report the outcome to COO2, including the root CI Cargo.toml finding
  status: pending
---

# Land PR #592 history jump accent flash

Get RUS422's history-jump accent flash (PR #592, queue entry q1107) onto main without rebuilding it. Confirm the landing, or fix it on its own branch and ship again if the queue rejects it.

## Todos

- [ ] Check whether q1107 / PR #592 has merged into main
- [ ] If it failed: merge main into the PR branch, keep main, re-apply the flash, fix the failing check
- [ ] If fixed: run fmt, clippy -D warnings, the file-size check and tests for aura-ui-terminal, aura-desktop and aura-ui
- [ ] If fixed: git_ship the PR branch and confirm it lands
- [ ] Report the outcome to COO2, including the root CI Cargo.toml finding

<!-- end of generated header: edit below -->

## Where things stand

PR #592 is open and has not merged. Its branch `aura/history-jump-brief-accent-flash-rus422` is at `fc0eb809`. That head is three main merges past the original commit `507b3ed0`, and the last of those merges resolved `rows.rs` onto main's `update_cache`. main is at `5232b1d4` (q1102). The branch does not contain q1102's three commits, but the queue reports that q1107 merges cleanly with `5232b1d4`. The diff against main touches 24 files: aura-desktop chat paint and select, aura-ui-terminal `chat_jump.rs`, a new `jump_light.rs`, `rows.rs` and the channel-history tests, aura-ui `design.rs`, and docs. It also lists aura-node gateway session state files, but those lines are only main changes the branch doesn't have yet, not part of the feature.

The GitHub "CI" checks on the PR (fmt, clippy, test, machete, hakari, MSRV) fail. They are not the gate. They fail the same way on main, with "could not find `Cargo.toml`", because the workflows still run at the repo root after the move into `repos/`. The merge queue runs its own checks from `.aura/merge-queue.toml` (`bash .aura/queue-check.sh build|test`), and those decide whether q1107 lands. I will not touch the root CI workflows. That is a separate problem, and I'll mention it to COO2 as a finding.

## Path A: q1107 lands

I will check `git merge-base --is-ancestor origin/aura/history-jump-brief-accent-flash-rus422 origin/main` and `gh pr view 592 --json state,mergedAt`. If both show the PR merged, the work is done and I report the merge commit to COO2. I make no code changes.

## Path B: q1107 fails (conflict, broken main or failing queue check)

I will work on the PR's own branch, not my fresh `aura/land-history-jump-accent-flash-pr-592-rus436` branch, so the fix updates PR #592:

- Check out the branch from origin with `git checkout -B aura/history-jump-brief-accent-flash-rus422 origin/aura/history-jump-brief-accent-flash-rus422`.
- Merge `origin/main`. On any conflict, keep main's code and re-apply only the flash. The flash pieces are `jump_light.rs`, the jump-flash block in `rows.rs`, the `chat_jump.rs` timing, the accent colours in aura-ui `design.rs`, the desktop `paint/marks.rs` and `select/light.rs` changes, and their tests.
- If the queue's failure is in a check rather than a conflict, read the queue comment on the PR and fix that cause on the branch.
- From `repos/aura-harness`, run `cargo fmt --all`, then `cargo clippy -p aura-ui-terminal -p aura-desktop -p aura-ui --all-targets -- -D warnings`, then `bash scripts/check_file_size.sh`, then `cargo test -p aura-ui-terminal -p aura-desktop -p aura-ui`.
- Check that the branch has a changelog entry under `repos/aura-harness/changelog.d/` and add one if it is missing.
- Call `git_ship` with a message naming the fix, then confirm the landing as in Path A.

## Decisions

- The GitHub Actions failures do not block landing, and I leave them alone because they fail on main too. I report them to COO2.
- If q1107 is still pending when I check, I wait and check again before I report. I don't re-ship a branch that is already in the queue.
