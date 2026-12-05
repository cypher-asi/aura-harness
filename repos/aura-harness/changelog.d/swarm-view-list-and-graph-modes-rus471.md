### SWARM tab: list and graph views

##### Added

- An open channel's SWARM tab has a `List | Graph` strip at its top. List is the live tree it showed before. Graph shows the swarm's layout: each machine (this computer, each cloud machine, the merge queue's cloud runner) is a box titled with its name and state, holding a slot for each agent on it (a placed member and the subagents it spawned there), each with its code, agent, state (working, starting, held, failed, idle, empty) and what it does. Wires run from a coordinator's or lead's machine to the machines of the members it runs; a link no wire shows is `← CODE` on the slot. It follows members live as they start, move and finish, pans with the wheel (sideways with Shift) or a drag when it overflows the panel, and a click on a slot opens that agent's chat or the runner's panel.
- The view picked is kept across restarts with the saved selection (`ui_selection.json`, `swarm_view`) and shared by every desktop tab.
- `PlacementState` now carries the cloud machine's name (`machine`) and, for an agent spawned on another agent's machine, that agent (`runs_on`).
