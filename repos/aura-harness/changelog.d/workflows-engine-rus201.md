### Workflows run

##### Added

- "Run now" runs a workflow. A new `aura-engine-workflows` crate walks
  its graph from the ignition, fills each node's prompt from what fired
  it and the steps before it, and has each node done by a new instance
  of its permanent agent, given the prompt as a turn through its kernel,
  so policy, approvals, records and traces apply as for any agent. Each
  attempt is bounded by the node's timeout (30 minutes by default) and
  retried as the node allows; a failure skips the rest, and a run can be
  cancelled. The run's log fills in live, step by step, and is kept in
  the store. A run the app stopped in is marked failed the next time.
- A node set to run in the cloud is refused with that reason for now,
  never run on this computer instead.
