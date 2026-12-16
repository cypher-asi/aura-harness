### The docked lists keep clear of `↓ N lines below`

##### Fixed

- In the desktop app, the header of a list docked under the chat (the
  to-do drawer, the queue, with `+N more` and its buttons) no longer
  rises into the chat's bottom line while that line holds the
  `↓ N lines below` label: the list starts under the labelled row, so
  a clear gap parts the label from the header at any window size. With
  the chat at its end, and no label, the list still runs up to the line.
  The terminal already kept them on rows of their own; tests now pin
  that at every height that shows the chat.
