### The copy notice counts characters with thousands separators

##### Fixed

- After a copy, in the terminal and the desktop app, the notice reads
  `Copied 12,345 characters` (and `Copied the code (1,234 characters)`)
  rather than `Copied 12345 characters`, as every other count the app
  shows does. The copied text itself is unchanged: it pastes exactly as
  the chat shows it.
