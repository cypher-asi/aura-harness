---
name: 'Land PR #599 system notice formatting'
overview: 'Get RUS427''s already-built system notice formatting (branch aura/format-system-notices-in-chat-rus427, PR #599) merged onto main through the merge queue, resolving conflicts or failures on that branch only if the queue rejects it.'
created_at: 2026-12-05T02:17:00Z
author: 69037351c8611b95835f73007db40d0688db50d9895ed4ffd3fab9651e66a97f
model: claude/claude-opus-5-5
machine: aura-rus439-6903
todos:
- id: check-status
  content: 'Re-check whether PR #599 landed or the queue posted a new failure'
  status: pending
- id: checkout-merge
  content: If needed, check out the rus427 branch and merge origin/main, keeping both sides
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, file-size check and tests of touched crates
  status: pending
- id: ship
  content: 'git_ship from the rus427 branch so PR #599 requeues'
  status: pending
- id: confirm
  content: Confirm the PR landed on main and report to COO2
  status: pending
---

# Land PR #599 system notice formatting

Get RUS427's already-built system notice formatting (branch aura/format-system-notices-in-chat-rus427, PR #599) merged onto main through the merge queue, resolving conflicts or failures on that branch only if the queue rejects it.

## Todos

- [ ] Re-check whether PR #599 landed or the queue posted a new failure
- [ ] If needed, check out the rus427 branch and merge origin/main, keeping both sides
- [ ] Run fmt, clippy -D warnings, file-size check and tests of touched crates
- [ ] git_ship from the rus427 branch so PR #599 requeues
- [ ] Confirm the PR landed on main and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

PR #599 is open and has not landed: its head `a7b565d3` is not an ancestor of `origin/main` (`c0ed811f`). The queue's only comment on it is an older conflict report against main at `6424997f` (in `chat/block.rs`, `chat/select/text.rs`, `chat_lines/doc/mod.rs` and `docs/design-system.md`); RUS427 resolved that afterwards with the merge that produced `a7b565d3`.

Main has moved three commits since (RUS432's rustfmt fix for aura-ui-terminal's module order). `git merge-tree` shows main merges into the branch cleanly, and the only file main adds relative to the branch is `changelog.d/main-fails-cargo-fmt-check-rus432.md`. So there is no conflict to resolve right now.

The GitHub Actions CI run on `a7b565d3` shows fmt, clippy, test and similar jobs failing within seconds with exit 101, but main's own CI runs fail the same way on every recent commit. The merge queue gates on `.aura/queue-check.sh`, not on those Actions jobs, so they are not what decides whether #599 lands.

## How I will land it

- First, re-check the PR with `gh pr view 599` and `git merge-base --is-ancestor`. If it has landed, the job is only to confirm that and report.
- If it is still waiting and the queue has not posted a new failure, leave it alone so a push does not restart its test, and check again later.
- If the queue reports a failure (conflict, broken main or failing check), check out `aura/format-system-notices-in-chat-rus427` locally from `origin`, merge `origin/main` into it and resolve any conflicts by keeping both sides. The feature is not rebuilt.
- Before shipping again, run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test` for `aura-ui`, `aura-ui-terminal`, `aura-app` and `aura-desktop`. Any function over 50 lines gets split into named steps, not allowed with a lint attribute.
- If the failure is `pacing::the_cursor_blinks_only_while_the_window_has_the_keyboard` in `aura-desktop`, rerun it alone a few times; if it passes, treat it as the known load flake and requeue without code changes.
- Ship with `git_ship` from that branch (not my own `aura/land-system-notice-formatting-pr-599-rus439` branch, which has no changes), so the queue updates PR #599 itself. The branch already has its changelog entry, `changelog.d/format-system-notices-in-chat-rus427.md`, so no new one is needed.

## What could go wrong

Other queued entries touch the same chat files. If one lands first and conflicts, the resolution keeps both sides' behaviour, then the same checks run before the next ship.
