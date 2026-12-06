### Members' unshipped work survives machine changes (phase 1)

##### Added

- Checkpoints: each channel member's unshipped work (its branch's
  commits, uncommitted changes and untracked files `.gitignore` doesn't
  exclude) is pushed to `refs/aura/wip/<member>/<branch>` on `origin`
  after every commit, at the end of every turn, every 10 minutes while it
  works and before destructive transitions. The member's branch is not
  touched and the merge queue never sees it. Untracked files over the
  size limit (100 MB) are skipped and recorded; files that look like
  secrets are stored, flagged and named to the coordinator. Settings:
  `.aura/checkpoints.toml`. See `docs/unshipped-work.md`.
- `aura node checkpoint|restore --member <hex>`, which the hub runs on a
  cloud machine over boxd exec.
- A new cloud machine (every placement, a replace included) and a
  member worktree here (first turn of each app run) restore the member's
  newest checkpoint before its next turn, which opens with a note saying
  so. A restore never overwrites uncommitted work, and local commits it
  moves a branch off are kept at `refs/aura/displaced/<branch>`.
- `get_agent_state`, `list_agents` and `channel_tasks` show each member's
  `work` (commits ahead, dirty files, last checkpoint, at risk);
  `<members_now>` and the member's row say "work at risk" after 30
  minutes unsaved or 3 failed checkpoints.

##### Changed

- `cloud_replace` and Replace machine go ahead once a checkpoint is
  confirmed; only when it fails does `accept_loss` decide, as before.
  `/cloud destroy`, `/local force` and `/local` checkpoint first.
- Archiving a member (`manage_members archive`, with a new `accept_loss`;
  the user's `/archive`, a second ask within 10 minutes accepting the
  loss) checkpoints its work first and is refused, with the unsaved
  commits and files named, when that fails. `/cloud` of a member
  worktree is refused the same way.
- A member that finishes its task is archived only once Aura saw its
  branch on origin with nothing left over; otherwise it stays and its
  coordinator is told.
