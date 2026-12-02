### Native chat, phase 1: the chat as a document

##### Added

- The terminal UI can describe the chat as a document of blocks and
  elements (paragraphs, headings, list items, quotes, code, tables,
  attachments, notices, the turn's footer) with no cells in it, for the
  desktop to draw natively later (`docs/desktop-native-chat.md`). A
  reply being written rebuilds only its new text. Nothing draws from it
  yet, so both front ends look as before.
- A sent or reloaded message keeps its attachments as sent, each with
  its upload id, so a front end can tell them apart.
