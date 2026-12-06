---
name: 'Land PR #456 queue-tab fix'
overview: Merge main into RUS304's branch, resolve the two conflicts so main's one-row day headings and RUS304's sort-by-last-change behaviour both stay, verify fmt/clippy/tests, and ship it back into the merge queue.
created_at: 2026-12-04T02:35:51Z
author: c6523a4d497547782b2ade877d81e35eca7a5397e11b67f9f89a7772be3965e0
machine: local
todos:
- id: checkout
  content: Check out RUS304's branch locally and merge origin/main
  status: completed
- id: resolve
  content: Resolve queue_rows.rs and channel_queue_days.rs docs; fix the heading-row assertion to +1
  status: completed
- id: sweep
  content: Sweep for stale two-row heading / DAY_HEADING_ROWS references
  status: completed
- id: verify
  content: Run fmt, clippy -D warnings, aura-ui-terminal and touched crates' tests, file-size check
  status: completed
- id: ship
  content: git_ship back into the merge queue and report to COO1
  status: completed
---

# Land PR #456 queue-tab fix

Merge main into RUS304's branch, resolve the two conflicts so main's one-row day headings and RUS304's sort-by-last-change behaviour both stay, verify fmt/clippy/tests, and ship it back into the merge queue.

## Todos

- [x] Check out RUS304's branch locally and merge origin/main
- [x] Resolve queue_rows.rs and channel_queue_days.rs docs; fix the heading-row assertion to +1
- [x] Sweep for stale two-row heading / DAY_HEADING_ROWS references
- [x] Run fmt, clippy -D warnings, aura-ui-terminal and touched crates' tests, file-size check
- [x] git_ship back into the merge queue and report to COO1

<!-- end of generated header: edit below -->

## What conflicts and why

PR #456 (`aura/queue-tab-out-of-step-with-the-queue-rus304`) has one real commit, `ac10bc8ce`, which makes the QUEUE tab order and group merges by when they last changed (`MergeEntry::changed_at`, falling back to `queued_at`), as `queue_status` does. Main has since landed PR #447, whose design-system rollout makes a day heading take one row instead of two and removes the blank row under it.

A dry `git merge-tree` of the branch against `origin/main` shows only two conflicting files, both in `repos/aura-harness/crates/ui/aura-ui-terminal/`. Everything else, including `queue.rs`, `folds.rs`, the merge-queue entry and the `aura-app` view changes, merges cleanly.

- `src/app/apps/channels/queue_rows.rs` conflicts only in the module doc comment. Main says "a heading takes one row"; RUS304's says the list is ordered by last change and refers to `DAY_HEADING_ROWS`, which no longer exists on main. The body already merges to RUS304's `entry.changed()` code. The resolution keeps RUS304's wording on order and grouping ("the one that changed last first, under a heading for each day they last changed on, as `queue_status` orders them") with main's "a heading takes one row and a merge [`QUEUE_ROWS`]".
- `src/renderer/tests/channel_queue_days.rs` conflicts in its module doc. The resolution combines them: merges under the day each last changed on (else was queued on), a heading one row beside the four of a merge, no blank row under a heading or after a day's last merge. RUS304's new test `test_a_merge_queued_one_day_and_landed_the_next_is_under_the_later_day` asserts `lexer == landed + 2`, which assumed the old two-row heading. Under main's layout the right value is `landed + 1`, the same as main's existing assertion `lexer == newer + 1`.

## How it gets done

I work in my own worktree on RUS304's branch, so `git_ship` pushes to the same branch and updates PR #456. I skip `git_start_task` because a fresh branch off main would open a new PR. If pushing that branch is refused, the fallback is a new branch that contains the same merge, shipped as a replacement PR, with #456 named in the report.

- Check out `origin/aura/queue-tab-out-of-step-with-the-queue-rus304` as a local branch of the same name.
- Run `git merge origin/main` and resolve the two files as described above.
- Search the merged tree for other references to two-row headings or `DAY_HEADING_ROWS` in RUS304's changes, such as the changelog entry or other doc comments, and bring them in line with main.
- From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, and the tests of the other crates the PR touches (`aura-exec-merge-queue`, `aura-app`, `aura-ui`). Also run `bash scripts/check_file_size.sh`.
- Fix whatever fails, then call `git_ship` to commit the merge, pull main again, push, and put the branch back in the queue.

## What could go wrong

- Main's layout may differ in more ways than heading height, for example in which test helpers or rows exist. Any other failing assertion in RUS304's tests gets fixed by keeping main's layout and RUS304's ordering.
- If the queue rejects the branch again, I fix the failure on the same branch and ship again.
