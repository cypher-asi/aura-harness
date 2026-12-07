### Members' unshipped work: the audit trail completed

##### Changed

- The app log (`member_log source=app`) now also records, with the
  member and its commits, a `cloud_replace` refused for unsaved work,
  the user's second `/archive` that accepts a loss (with the last branch
  tip read), and every `recover_work` pick (the checkpoint the target
  got, and both members).
- Archived members' worktrees and checkpoint refs share one recovery
  window check.

##### Added

- Tests for `checkpoint_now`, `unsaved_work`, `recover_work` and
  `git_checkpoint`, the recovery window and the new audit lines.
