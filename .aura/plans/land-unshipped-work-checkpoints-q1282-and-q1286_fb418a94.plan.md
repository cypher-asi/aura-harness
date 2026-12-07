---
name: Land unshipped-work checkpoints q1282 and q1286
overview: Follow RUS565's two queued branches (phase 1 q1282, phase 2 q1286) through the merge queue to main, fixing only what a merge with main breaks, without changing the design.
created_at: 2026-12-06T05:12:25Z
author: 93e63c362dfe07c020e2149531d6e9af52968864d946a1bbad3cad4ff427bad2
model: claude/claude-opus-5-5
machine: aura-rus593-93e6
todos:
- id: wait-q1282
  content: Wait for the queue report on q1282 (phase 1)
  status: pending
- id: wait-q1286
  content: Wait for the queue report on q1286 (phase 2)
  status: pending
- id: fix-if-needed
  content: 'On failure or conflict: merge main into the branch, fix, run checks, reship'
  status: pending
- id: report
  content: Report the outcome to COO2
  status: pending
---

# Land unshipped-work checkpoints q1282 and q1286

Follow RUS565's two queued branches (phase 1 q1282, phase 2 q1286) through the merge queue to main, fixing only what a merge with main breaks, without changing the design.

## Todos

- [ ] Wait for the queue report on q1282 (phase 1)
- [ ] Wait for the queue report on q1286 (phase 2)
- [ ] On failure or conflict: merge main into the branch, fix, run checks, reship
- [ ] Report the outcome to COO2

<!-- end of generated header: edit below -->

## Where things stand

Both branches are on origin and already queued. Phase 1 (`aura/unshipped-work-checkpoints-phase-1-rus565`, q1282) is two commits on top of a main merge and sits 35 commits behind `origin/main`. Phase 2 (`aura/unshipped-work-checkpoints-phase-2-rus565`, q1286) contains phase 1 plus its own commit and a later main merge, 21 commits behind. A `git merge-tree` of each against current `origin/main` reports no textual conflicts, so the expected path is that both land with no work from me.

The queue (`.aura/merge-queue.toml`) batches up to 4 entries and runs `bash .aura/queue-check.sh build` and `test`; its outcome is reported back to me, so I wait for that report and do not poll GitHub (Actions is billing-locked).

## If an entry fails or the queue warns of a conflict

- Start a fresh branch is not appropriate here: the fix belongs on the entry's own branch, since the queue tracks that branch's PR. I check out the failing branch (phase 1 first, because phase 2 is built on it), merge `origin/main`, and resolve conflicts keeping both sides' intent.
- I then run the project's checks for `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of `aura-app`, `aura-cli`, `aura-ui` and `aura-ui-terminal`, and `bash scripts/check_file_size.sh`.
- I fix only what the merge broke, with no design change and no new features; `docs/unshipped-work.md` stays the reference.
- If a failing test lies in code the branches did not touch, I report it as flaky or as main being broken and requeue instead of working around it.
- If phase 1 needed a fix, I merge the fixed phase 1 into phase 2 as well, so phase 2 does not land a stale copy, then ship both again with `git_ship` from their branches.

## Done

Both q1282 and q1286 have merged into main. The report to COO2 is one line if nothing went wrong, otherwise a short list of what broke and how it was fixed.
