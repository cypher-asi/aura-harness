### A member's plan row counts its steps and names its stage

##### Fixed

- A cloud channel member's plan row no longer sits at `0/N · plan` while
  it works. The hub dropped the todo lists the member's machine streams,
  the build never seeded the machine's todo list with the plan's todos,
  and the row never carried the factory's stage. The row now counts the
  plan's finished steps live, says `plan · building` then
  `plan · shipping`, reaches N/N, and goes once the plan is complete, in
  the terminal and the desktop alike.
- A local member's plan row keeps its stage as its turn updates the plan,
  and shows `plan · shipping` while it ships.
- `channel_tasks` gives a cloud member's plan and progress, also once its
  work has shipped.

##### Changed

- A cloud member's build prompt lists the plan's todos with their ids and
  asks the member to start its todo list with them.
