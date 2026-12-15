### Channel right panel: Members, Queue, Tasks, Info, History

##### Changed

- An open channel's right panel lists its tabs as MEMBERS, QUEUE, TASKS,
  INFO and HISTORY, in the terminal and the desktop app.
- A channel opens on the tab last picked in a channel, across switching
  channels and leaving CHANNELS, until the app restarts. Before one is
  picked it opens on MEMBERS.

##### Added

- HISTORY lists the merges that landed in the channel's queue beside the
  user's messages, under the day each landed, with a green dot and
  `merged into <target> · <agent>`. Picking one opens the entry in full,
  as QUEUE does.
