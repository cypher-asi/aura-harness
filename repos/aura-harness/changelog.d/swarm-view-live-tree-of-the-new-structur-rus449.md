### SWARM tab: a live tree of the channel

##### Changed

- An open channel's SWARM tab now shows a live tree of who is doing what: the channel, its coordinator, the leads and members under it, the members each lead runs, and the subagents each member started. Each agent's row shows its task, its stage in the software factory with its plan's progress (`building 3/5`), where its branch is in the merge queue (`testing build 42%`, `queued #2`, `parked`, `landed`, `merge failed`) and how many messages wait in its queue. A spinner shows while it works, and a failed, held, starting or waiting agent shows the same status line as in MEMBERS. The channel's row sums up its agents and its merge queue.
- Clicking a row opens that agent's chat, as MEMBERS does. The chevron folds an agent over what it started. Finished members fold under an `N finished` row and archived members under ARCHIVED, and both start closed. The rows are the shared list rows, so the desktop and a terminal show the same tree, and the wheel scrolls it.
- The channels list now tells the app where each member is in the software factory (`AgentSummary::factory`), with the plan progress the hub follows for cloud members.

##### Removed

- SWARM's four-level canvas (archived, active, merge runner, main), its moving task and merge slots, and the view it opened over the chat. The GRAPH tab's canvas is unchanged.
