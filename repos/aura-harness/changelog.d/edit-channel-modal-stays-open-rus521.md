### Dialogs stay open while the session sends updates

##### Fixed

- A model chosen before its sign-in finished no longer closes whatever
  dialog is open once the sign-in completes. Only the model selector it was
  picked in closes, so an Edit channel or other form keeps what was typed.
- New tests send a busy channel's updates (posts, member lists, title
  changes, queue entries, agent switches, turns, notices, approvals) past
  every dialog that can be opened in a test and past a channel's
  right-click menu, in the terminal UI and in the desktop window. Each
  stays open with its text, cursor and focus unchanged.
