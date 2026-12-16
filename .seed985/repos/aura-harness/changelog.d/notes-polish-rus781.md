### Notes polish: toolbar, drag to move, edit preview, send to channel

##### Added

- A selection toolbar in the Notes editor: bold, italic, underline,
  code, copy, and Ask, which quotes the selection to the note's sidekick.
- Drag a note or folder onto a folder or root in the Notes list to move
  it; the row it lands in is lit while held over it.
- While the sidekick's `edit_note` call streams, the note shows what it
  will do: the text it takes out struck through, what it puts in in
  green, outside undo and autosave (`aura_core_notes::edit_preview`).
- "Send to channel": `c` in the Notes list or Ctrl+Shift+S sends the
  note open to a channel's chat, picked by typing or Tab.
