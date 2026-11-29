### A reused member starts a new task on a fresh conversation

##### Added

- When the coordinator assigns a member it already has new, other work,
  the member starts it on a fresh conversation, as a new session does,
  and doesn't carry the last task's conversation into it. A follow-up on
  the same subject carries on. `assign` takes `fresh: true/false` to
  decide either way. The member's memories, plans, workspace and code
  stay, and the old conversation can still be resumed.
