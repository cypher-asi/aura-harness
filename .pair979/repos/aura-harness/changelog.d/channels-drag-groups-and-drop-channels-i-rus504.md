### Drag channel groups, and drag channels into and out of groups

##### Added

- In CHANNELS, a group's heading is now a drag handle in the terminal
  and the desktop app: dragging it moves the group, with its channels,
  above or below the other groups. A click on the heading still folds
  or opens the group.
- A dragged channel now crosses group borders: dropped on a channel it
  takes that channel's place and joins its group, or leaves its group
  for the ungrouped channels; over a group's heading from above it goes
  first in that group (a folded group opens), and from below it goes
  last in the group above, or among the ungrouped channels.
- The new group order and each channel's group are saved with the
  channel order, so they survive a restart and match in every tab.
  Esc mid-drag puts back both the order and the groups.

##### Fixed

- Dragging a channel in the desktop app's CHANNELS list now redraws at
  every step, with the drop line, instead of seeming stuck until the
  button came up.
