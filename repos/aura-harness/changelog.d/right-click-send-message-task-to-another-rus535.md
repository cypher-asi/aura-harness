### Send to channel: move a message or to-do sent to the wrong channel

##### Added

- Right-clicking a queued message, a sent message in the chat, a to-do of
  a plan card or a TASKS row now offers **Send to channel ▸**. Its
  submenu lists every other channel in the sidebar's order. Picking one
  moves the item to that channel's coordinator, as if the user had sent it
  there.
- The terminal reaches the submenu from the keyboard: select a queued
  message with Shift+Up, then press the Menu key or Shift+F10.
- The moved item stays where it was, marked. A message keeps its row,
  greyed, with "↪ moved to #channel" linking to the channel, and the mark
  survives a restart. A to-do stays on its list, cancelled and marked
  "(moved to #channel)".
- A sent message whose turn runs, and an in-progress to-do, offer **Stop**,
  which stops that agent's turn alone. Until it is stopped, "Send to
  channel" is disabled with the hint "stop it first".

##### Changed

- New `UiEvent::SendToChannel` and `ChannelCommand::Moved`.
  `MessageData` has `moved`.
- The todo lines gain `<todo_moved>` and `<todo_added>`.
