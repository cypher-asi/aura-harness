### The card of a channel's agents at work shows their shared place once

##### Changed

- The card the pointer on a channel's count of agents at work opens no longer repeats the repo, folder and `Local`/`Cloud` for every agent. It groups the agents by where they work: each group shows its repo and folder with `Local` or `Cloud` once, then how many agents work there, then each agent's code and task with its own branch under it. Agents in different repos, folders or placements get one group each; an agent with no branch shows its heading alone.
- The hover cards (agents at work and a channel member) share one popup component. On the desktop its frame is a single 3 px border on the card's outside, with no thin line inside a dark band as before; a terminal keeps the rounded border.
