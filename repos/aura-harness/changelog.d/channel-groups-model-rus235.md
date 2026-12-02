### Channel groups are kept between runs

##### Added

- The saved selection (`ui_selection.json`) keeps the user's channel
  groups: each group's name, its channels and whether it is folded, in
  the order they were made. A channel is in one group at most, and a
  file from before groups reads with none. The desktop shares the
  groups across its tabs as it shares the channel order. Nothing shows
  them yet.

##### Changed

- The terminal saves the selection as it changes, on a writer off the
  frame loop, not only on closing, so a crash no longer loses the open
  channel, the dragged order or the groups.
