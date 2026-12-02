### Sender and time over coordinator replies

##### Added

- In a channel's chat, each reply from the coordinator now starts with
  a quiet gray line naming it and saying when it was sent, such as
  `@ CO1 · 3m ago`. Agents' posts in the same chat get the same line
  (`@ RE36 ↩ · 2m ago`) where they showed only a bare label.
- The time reads `just now`, then `15s ago`, `3m ago` and `2h ago`, and
  moves on by itself while the message is on screen. A message older
  than a day shows its local date and time (`yesterday 14:32`,
  `Nov 26, 14:32`). Only that one line is redrawn when its time
  changes, and only while it is on screen.
