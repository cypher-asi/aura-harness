### Agent links light up under the pointer everywhere

##### Fixed

- In the desktop's chat, the link under the pointer is underlined on
  every line it is on, in its own color: an agent code such as `RUS207`
  in the accent, a web link in its muted gray. Before, links and agent
  codes looked the same with the pointer on them; only the cursor
  changed.
- The pointer turns into a hand over every link, not only the chat's:
  an entry's agent code, branch, PR and actions on a channel's QUEUE,
  the Agent and other links in a merge's detail, and HOST's preview
  links.

##### Changed

- Links on the grid take their hovered look from one place,
  `design::link_style` and `design::agent_link_style`, which QUEUE's
  rows and the Info documents (a merge's detail, HOST) now use.
