### A coordinator sees why a member is stuck, and can archive, stop, retry or fall back

##### Added

- `member_log`, a coordinator's read of a member of its channel: one of
  its last 5 turns from its record, this app's log lines about it, or
  the end of its cloud machine's node log (`CloudHub::node_log`).
  Redacted, cut to 2,000 characters by default (at most 4,000), the
  newest part kept.
- `manage_members`, a coordinator's action on up to 20 members of its
  channel: `archive` finished ones, `unarchive` archived ones, `stop` a
  turn, `retry` a held one now (once per 10 minutes), and `fallback_zos`
  (only with `user_approved`) or `fallback_off` for its plan-limit
  fallback. It wakes nobody: what the coordinator asked of a member it
  archives or stops is taken back first, and each member's chat says
  what was done.
- Word of a member held on a sign-in or plan limit, once per member
  until a model call of its own works: a notice to the coordinator when
  it can fix it (a cloud member's machine that predates a second account
  of the plan: `cloud_replace` it), else a post to the channel, which
  runs no model.
- `get_agent_state` and `list_agents` rows say when a member's node
  update failed, its machine's disk is low, or it runs on zOS credits.

##### Fixed

- A member held on a plan limit showed as free to its coordinator, and
  `assign` said its work was starting now. Its line in the `<channel>`
  block now says `held: plan limit` (or `held: sign-in`, `held:
  retrying`, `starting`, `stalled`, `failed`), `get_agent_state` says
  `waiting on a plan limit` with why, and `assign` says its work waits.
