### Every text field selects with the mouse

##### Added

- The lists' search rows, a channel group being renamed and the channel
  form's Slug, Title and Description fields select with the pointer as
  the chat input does, in the desktop app and the terminal: drag to
  select, Shift+click to extend, double-click for a word, triple-click
  for the whole field. A drag held past either end scrolls the field a
  character at a time, and a right click opens the text menu (Cut,
  Copy, Paste, Select all) on the field, over the channel form too.
- Ctrl+X, Ctrl+C and Ctrl+V work on those fields' selection.

##### Changed

- One-line fields keep the text where it is while the caret moves
  inside it (`components/line_view.rs`), so a click never shifts it.
  The channel form's caret is a lit cell instead of an inserted `▏`.
