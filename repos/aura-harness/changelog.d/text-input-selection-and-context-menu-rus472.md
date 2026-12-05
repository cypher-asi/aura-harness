### Text fields select like desktop text fields, and a new context menu

##### Added

- The chat input (and the sign-in and integration prompts typed in it)
  selects with the pointer in the desktop app and the terminal: drag to
  select, Shift+click to extend, double-click for a word, triple-click
  for the line (the whole field when it is one line), and a drag after
  a double or triple click grows by words or lines. Holding a drag above
  or below the box scrolls it a row at a time.
- Shift+Left/Right/Home/End (with Ctrl or Alt, by a word) select in
  every text field built on the shared line editor: the input, the
  lists' search boxes, a group being renamed and the channel form.
  Shift+Up/Down select by a row in the input.

##### Changed

- The right-click menu is one self-contained component with its look in
  one place (`components/menu/look.rs`): a card with a 1 px border and
  3 px rounded corners, the highlight full bleed from border to border,
  and on the desktop taller items with more room inside the card.
- The text menu's Paste is greyed out when the clipboard is known to be
  empty.
