### Recovering members' unshipped work (phase 2)

##### Added

- Coordinator tools `checkpoint_now`, `unsaved_work` and `recover_work`:
  save a member's work now, list who has unsaved work, and list a
  member's checkpoints and kept worktree and restore one into it or
  another member.
- Member tool `git_checkpoint`: saves the work as a checkpoint, with no
  branch push, PR or merge queue entry.

##### Changed

- Archived members' worktrees are kept for their project's recovery
  window (`keep_days`, 7 by default) before they are removed.
- A branch's checkpoint refs are deleted once it lands; an archived
  member's once its recovery window is over.
