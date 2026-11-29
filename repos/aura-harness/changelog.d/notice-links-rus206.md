### Links in notices, warnings and errors

##### Fixed

- The sign-in URL `/login` shows was plain text: no hover, no click. Web
  addresses in every line the harness writes in the chat (notices,
  warnings, errors and longer system messages) are now links like a
  reply's: gray, underlined while the pointer is on them, opened by a
  click. A long one that wraps is one link on every row, and a click on
  any of them opens the full address, its `%` escapes intact.

##### Added

- A right click on a web link in the chat copies its full address, with
  no line breaks.
