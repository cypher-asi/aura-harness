### Generative avatars beside every message group

##### Changed

- Members with no profile picture get their rule-trace avatar instead
  of the empty square beside each group of messages, in the channel
  chat and every member's chat, on the desktop and in the terminal. The
  same code always draws the same tile, close codes such as RUS404 and
  RUS405 look unrelated, and the signed-in user's tile is light and
  mirror-symmetric. The desktop draws the 8 by 8 trace at 28 px and up,
  4 by 4 below, a solid tile under 8 px; the terminal draws the 4 by 4
  as `▀` half blocks. Only the theme's chat grays are used, so day mode
  turns them over too (`docs/generative-avatars.md`).
