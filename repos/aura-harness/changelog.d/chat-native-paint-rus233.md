### Native chat, phase 4: the desktop paints the chat itself

##### Added

- With `AURA_DESKTOP_NATIVE_CHAT=1`, the desktop app draws the chat's
  conversation natively instead of in terminal cells: text wraps in
  pixels in Inter, code sits in a rounded box with its language and a
  copy icon, tables line up in columns, your messages sit on a rounded
  band, and a sent message's files show as cards with their name and
  size (images as placeholders until thumbnails come). Tool steps and
  diffs keep their columns. Only what is on screen is laid out. Off by
  default; scrolling by pixels, clicks and selection come next
  (`docs/desktop-native-chat.md`).
