---
name: 'Land q1279: separate chat and terminal drafts'
overview: See RUS575's queued branch (q1279) through to main. If the queue fails it or warns of a conflict, merge main into the branch, fix it, rerun the checks and ship again.
created_at: 2026-12-06T04:33:04Z
author: 8141970d32ab4acd8719ea3cd29ce2192782b16676b73a519693accc7e09c0ad
model: claude/claude-opus-5-5
machine: aura-rus582-8141
todos:
- id: watch
  content: Check whether q1279 landed on main or failed/conflicted
  status: pending
- id: merge
  content: If needed, merge origin/main into RUS575's branch keeping both sides
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and the two crates' tests
  status: pending
- id: ship
  content: Push/ship the fixed branch and watch until it is on main
  status: pending
- id: report
  content: Report the result to COO2
  status: pending
---

# Land q1279: separate chat and terminal drafts

See RUS575's queued branch (q1279) through to main. If the queue fails it or warns of a conflict, merge main into the branch, fix it, rerun the checks and ship again.

## Todos

- [ ] Check whether q1279 landed on main or failed/conflicted
- [ ] If needed, merge origin/main into RUS575's branch keeping both sides
- [ ] Run fmt, clippy -D warnings, file-size check and the two crates' tests
- [ ] Push/ship the fixed branch and watch until it is on main
- [ ] Report the result to COO2

<!-- end of generated header: edit below -->

## Where things stand

RUS575's branch `aura/separate-chat-and-terminal-drafts-rus575` sits two commits ahead of main (`f67601021a`). One commit is the fix, `8012b5b568`; the other merges main back into the branch. The fix changes 14 files: the new `app/chat_drafts/` module and its tests, plus `agent_switch.rs`, `agent_views.rs`, `chat_tabs`, `input_state.rs`, `mentions`, `queue_panel` and `app/tests/commands_and_shell.rs` in aura-ui-terminal. In aura-desktop it adds `shell/pointer/tests/terminal_draft.rs`. It also adds the changelog entry `changelog.d/separate-chat-and-terminal-drafts-rus575.md`. The branch has not landed yet.

I ran a trial merge with `git merge-tree` against the two neighbouring branches, RUS572's `terminal-typed-text-font` (q1275) and RUS574's `chat-inline-code-box-with-more-padding-2` (q1278). Neither produced a conflict, so the most likely result is that q1279 lands on its own.

## Steps

- Check whether q1279 has landed with `git fetch` and `git merge-base --is-ancestor origin/aura/separate-chat-and-terminal-drafts-rus575 origin/main`, and look for a queue comment on the PR with `gh pr list --head ... --state all`. If it is on main, the task is done.
- If the queue fails the entry or warns of a conflict, check out RUS575's branch locally and merge `origin/main` into it. Resolve every conflict and keep both sides: RUS572's font change and RUS574's padding change stay alongside the per-agent draft storage.
- Run the checks from `repos/aura-harness`:
  - `cargo fmt --all -- --check`
  - `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `bash scripts/check_file_size.sh`
  - `cargo test -p aura-ui-terminal -p aura-desktop --tests`
- Confirm that the fix's own tests pass, `app::chat_drafts::tests` and `shell::pointer::tests::terminal_draft`.
- Push the fixed result back to the same branch with `git_push` (branch `aura/separate-chat-and-terminal-drafts-rus575`) so q1279 is retried with its changelog entry unchanged. If pushing to the archived agent's branch is refused, carry the merge on my branch `aura/separate-chat-terminal-drafts-land-q1279-rus582` and use `git_ship` instead.
- Keep watching until the change is on main, then send COO2 a short report.

## Risks

Main moves ahead of the branch while the 17 entries in front of it land. A conflict would most likely show up in `app/mod.rs`, `agent_views.rs` or the shared test modules, where several UI changes touch the same lines. Neither file should end up over the 500-line limit. If one does, I will split the new code into its own module and leave the existing code as it is.
