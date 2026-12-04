### The task queue's `+N more` turns into `less` in the same spot

##### Changed

- Once `+N more` has expanded the TO-DO list above the chat's input (in
  agent chats, channels and member chats, in the terminal and on the
  desktop with the native chat on or off), the same header button now
  reads `less`. It sits in exactly the same cell, with the same width and
  style, so nothing beside it moves. Clicking it collapses the list back
  to its first view with `+N more` again. The toggle works as often as
  you click it, and keeps working as to-dos are added or finish while
  the list is expanded. `Alt+L` still collapses it too.
- The `Show less` row that sat under the last loaded to-do, often out of
  sight in a long list, is gone. While expanded, the next 20 to-dos load
  as you scroll to the end of those loaded (`Alt+M` still loads them
  too). The queued-messages panel keeps its `Show less` row.
