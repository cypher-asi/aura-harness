### The left-panel search caret blinks

##### Fixed

- The caret in the left panel's search row (the magnifier row above
  each list) blinks like the chat input's instead of standing as a
  steady white block. In the desktop it is the chat input's caret: the
  same 2px bar, colour and height, the same 530 ms blink, solid again
  after a key and while the window is unfocused, and gone once the
  search loses focus, when the chat input's caret comes back. The chat
  input no longer shows a second caret while the search is typed into.
- In the terminal UI the search row's caret is the terminal's own
  cursor, as the input box's is, so it blinks the way the terminal
  blinks it.
