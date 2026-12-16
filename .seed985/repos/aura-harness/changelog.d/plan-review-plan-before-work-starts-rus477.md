### `/plan`: review a plan before work starts

##### Added

- `/plan <request>` in a channel's chat now goes to the coordinator,
  which hands it out as plan-only work: the member writes its plan and
  stops, in plan mode, and the plan waits in the channel for the user's
  review. The user proceeds with it as written or edited, or cancels it;
  cancelling archives the member and cancels the coordinator's todo, so
  nothing is left behind. Plain messages still plan and build with no
  approval step.
- `assign` takes `plan_only`; work assigned in a turn that started from
  `/plan` is plan only whatever the call says.
- Members show a `reviewing` stage while their plan waits, which survives
  a restart; the stall sweep leaves them alone.

##### Changed

- A `/plan` with a request in a channel no longer starts a planner
  member; a bare `/plan`, or `/mode plan`, still does.
