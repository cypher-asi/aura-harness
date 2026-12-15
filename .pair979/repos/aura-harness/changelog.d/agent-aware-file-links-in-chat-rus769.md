### Chat file links open the member's own copy of a file

##### Fixed

- Clicking a file path in the chat now opens the copy in the checkout of
  the member it belongs to: a member named in the same sentence ("the
  plan is at `.aura/plans/x.plan.md` in RUS765's checkout"), else the
  message's author, else a member named in the same paragraph. A local
  member's file opens from its worktree; a cloud member's is read from
  its machine. Paths on main and in your own checkout still open: the
  agent on screen's workspace and the project folder are looked in next.
  Before, the app looked only in the agent on screen's workspace, so a
  file in a member's checkout said "No file". A file from another
  member's checkout is titled with whose it is.
- A file found nowhere now says every place looked in, with why a
  machine could not give it: "No file x.rs in RUS765's cloud machine
  (asleep) or this agent's workspace".

##### Added

- Agents can name a member's copy outright as `RUS765:path` (in
  backticks, `:line` allowed after), which links to that checkout.
  Coordinators, leads and members are told so in their channel rules.
