### Ctrl+A, a right-click text menu and copying from the chat

##### Added

- Ctrl+A (or Cmd+A) selects all of the input's text, and of a dialog
  field or a channel group's name being typed. Typing, deleting or
  pasting replaces the selection, Ctrl+C copies it and Ctrl+X cuts it.
  Ctrl+X with nothing selected still makes the chat full screen, and
  Ctrl+A no longer jumps to the start of the line (Home does).
- A right click in the input box opens a text menu with Cut, Copy, Paste
  and Select all, each greyed out where it does nothing. A right click on
  the chat opens one with Copy. Both are one shared menu, and the menu
  component now has disabled rows, which the keys pass over.

##### Fixed

- In the desktop app, letting go of a drag (or a double or triple click)
  over the chat copies the selected text, as the rest of the app already
  did, with the same "Copied N characters" notice.

##### Changed

- A right click in the input box, or in a sign-in or integration prompt,
  opens the text menu instead of pasting at once. A password, code or
  secret key is never copied or cut.
