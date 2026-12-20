### Agents switch plan mode themselves

##### Added

- `enter_plan_mode` and `exit_plan_mode`: every agent that works, on this
  computer or a cloud machine, moves itself into plan mode when it judges
  a plan should come first, and out of it to build. Leaving while the
  software factory plans its task moves the task on to its build, so the
  work is still shipped and reported. Coordinators and sub-agents have
  neither, `read-only` and `debug` stay the user's to leave, and at the
  `ask` and `strict` levels leaving asks first.

##### Changed

- `assign` to a member that has a task, without `fresh` or `plan_only`,
  follows on from that task: its turn starts in build mode instead of
  planning first. A member's first assignment, a `fresh` one and a
  plan-only one still plan first.
- A member can leave plan mode while its `/plan` plan waits for review;
  the review then ends and the channel is told. Its instructions say to
  do so only when told to build.

##### Fixed

- A member could be left in plan mode, unable to commit or ship, with
  nobody but the user able to change it. An assignment that arrived while
  its member was building reset the member to "plans first": the build's
  ship step was dropped and the next turn planned again on top of built,
  uncommitted work. Delivery no longer moves a member that builds or
  ships, and a restart never sends one back to planning.
- A review mark left from earlier plan-only work no longer sends a new
  task's plan to review, and an archived member no longer comes back in
  plan mode, planning a task long gone.
