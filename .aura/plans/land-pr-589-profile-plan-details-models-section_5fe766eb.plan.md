---
name: 'Land PR #589 (Profile plan details + Models section)'
overview: 'See PR #589 onto main through the merge queue (entry q1105), with no rebuild of the feature. Fix only what the queue reports, on the PR''s own branch.'
created_at: 2026-12-05T02:14:46Z
author: 9904f7955cca9b4b9af3da78eb20123fc7420f46bc1ad8da4a129edae763fcf0
model: claude/claude-opus-5-5
machine: aura-rus437-9904
todos:
- id: watch
  content: 'Watch q1105 for PR #589 until it merges or fails'
  status: pending
- id: fix
  content: 'If it fails: check out the PR branch, merge main, fix conflicts and missing linked/token_tail fields'
  status: pending
- id: checks
  content: 'If fixed: run fmt, clippy -D warnings, the file-size check and the touched crates'' tests, then git_ship again'
  status: pending
- id: report
  content: 'Confirm #589 is on main and report to COO2'
  status: pending
---

# Land PR #589 (Profile plan details + Models section)

See PR #589 onto main through the merge queue (entry q1105), with no rebuild of the feature. Fix only what the queue reports, on the PR's own branch.

## Todos

- [ ] Watch q1105 for PR #589 until it merges or fails
- [ ] If it fails: check out the PR branch, merge main, fix conflicts and missing linked/token_tail fields
- [ ] If fixed: run fmt, clippy -D warnings, the file-size check and the touched crates' tests, then git_ship again
- [ ] Confirm #589 is on main and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

PR #589 (`aura/profile-plan-details-models-section-rus419`) is open. Its only queue comment, from 01:45, is an older build failure. Two terminal tests, `renderer/tests/channel_queue_details.rs` and `renderer/tests/footer_model_button.rs`, were missing `linked` in `UiCommand::SetModels`. Commit `e541025021` fixed that at 02:03, and the branch now sets `linked: Vec::new()` in both. After that fix the branch merged main again and was re-shipped as q1105.

Since the branch last merged main, main has gained only one file, the changelog fragment `changelog.d/main-fails-cargo-fmt-check-rus432.md`. `git merge-tree` of the branch against `origin/main` comes out clean. No new `SetModels` caller has come in from main, so q1105 should pass as queued.

## Phase 1: Watch q1105

- Poll `gh pr view 589 --json state,mergedAt,comments` until the PR is merged or the queue adds a new failure comment.
- If it merges, confirm that `origin/main` contains the branch head and report that it landed. Nothing else needs doing.

## Phase 2: Only if the queue rejects it

The work happens on the PR's own branch, not on my `rus437` branch:

- Run `git checkout -B aura/profile-plan-details-models-section-rus419 origin/aura/profile-plan-details-models-section-rus419`, then `git merge origin/main`.
- Keep main's code wherever the two sides conflict. Every `UiCommand::SetModels` literal that comes in from main gets `linked: Vec::new()`, and every new linked-account literal gets `token_tail`. Use `git grep -n "SetModels {"` to find them.
- If `held_members.rs` conflicts with PR #597 (RUS425), keep the changes from both sides in that test.
- If the desktop strip-slide test fails, check that the sample plan in the fixture is still "active". The changelog fragment's Notes already mention this.
- From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test` for the crates touched: aura-ui, aura-ui-terminal, aura-desktop and aura-app.
- Run `git_ship` from the PR branch, then go back to Phase 1.

## Report

Tell COO2 whether #589 landed, which queue entry merged it, and any fix that was needed.
