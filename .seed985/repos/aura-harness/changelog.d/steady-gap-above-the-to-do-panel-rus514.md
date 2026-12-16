### The to-do drawer keeps its place when `↓ N lines below` comes and goes

##### Fixed

- In the desktop app, the list docked right under the chat (the to-do
  drawer, the queue, the plan bar or the benchmark panel) always keeps
  the gap under the chat's bottom line that it had while
  `↓ N lines below` showed. It used to rise half a row onto the line
  at the chat's end, so scrolling up or back down moved the drawer and
  its rows. A list stacked under another still runs up to the border
  they share. Tests in the desktop app and the terminal UI check that
  the label moves no row under the chat.
