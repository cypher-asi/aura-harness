---
name: See q1306 land on main
overview: Watch q1306 (aura/terminal-keeps-shell-state-rus598) through the merge queue and fix the branch if the queue fails it or flags a conflict, until it is on main.
created_at: 2026-12-06T06:27:35Z
author: 53fac3a03300b44f1759a0376c2e85874026de2b251d94f028bc70426b713627
model: claude/claude-opus-5-5
machine: aura-rus598-53fa
todos:
- id: watch
  content: Poll origin/main until it has q1306, checking merge-tree after each landing
  status: pending
- id: fix-requeue
  content: 'If it fails or conflicts: merge main, resolve, fix, run the checks, git_ship again'
  status: pending
- id: report
  content: Confirm the merge commit on main and report
  status: pending
---

# See q1306 land on main

Watch q1306 (aura/terminal-keeps-shell-state-rus598) through the merge queue and fix the branch if the queue fails it or flags a conflict, until it is on main.

## Todos

- [ ] Poll origin/main until it has q1306, checking merge-tree after each landing
- [ ] If it fails or conflicts: merge main, resolve, fix, run the checks, git_ship again
- [ ] Confirm the merge commit on main and report

<!-- end of generated header: edit below -->

## Where it stands

The branch `aura/terminal-keeps-shell-state-rus598` is at `6ae5acda03`, queued as q1306. Main is at q1286 (`381c837a0c`), so about 20 entries are ahead of it. `git merge-tree` of the branch against the current `origin/main` merges cleanly, so nothing conflicts today. The pre-ship check (`bash .aura/queue-check.sh test`) passed on the branch merged with main at ship time.

## How I will follow it

- Fetch `origin` from time to time and check whether `origin/main` has a commit merging the branch (`git branch -r --contains 6ae5acda03`, or a `q1306` merge line in `git log origin/main`).
- After each landing ahead of it, run `git merge-tree` against the new main to catch a conflict before the queue does. RUS582 (q1279) and RUS597 change `app/keys/chat.rs`, where my branch changes one line, so that file is the likeliest conflict.

## If the queue fails it or flags a conflict

- On my branch, merge `origin/main` and resolve the files the queue names. In `keys/chat.rs`, keep their input changes and keep `Message::shell_at(&command, &self.shell_prompt)` in `run_terminal_command`.
- If a test fails, run it on my branch and on main to tell my regressions from flakes. Fix my own regressions with a test. For a flake, rerun it and, if it fails again, fix the race as I did for the channels-list order.
- Run fmt, clippy with `-D warnings` and the tests for the crates touched, then `git_ship` on the same branch to requeue.

## Done

The plan is done when `origin/main` contains the branch. The report then names the merge commit.
