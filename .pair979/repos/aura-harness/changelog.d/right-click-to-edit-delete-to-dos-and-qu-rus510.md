### Right-click to edit or delete to-dos and queued messages

##### Added

- A right click on a to-do in the drawer under the chat opens a menu with
  Edit and Delete (Copy first while text is selected), in the terminal and
  the desktop app. Edit opens EDIT TO-DO on its text and Save rewords it;
  Delete asks for `y`, then takes it off the agent's list. The change shows
  at once and reaches the agent as a note: an agent at rest has its list
  changed and reads the note at its next turn, a working one gets it in its
  running turn. See `docs/todo-and-queue-edits.md`.
- A right click on a queued message offers Edit and Delete too: Edit puts
  it back in the input, as its `✎` does, and Delete asks for `y`, then takes
  it out of the queue. Work that isn't a typed message offers only Delete.

##### Changed

- Removing a queued message that already started now says so, as editing
  one did, instead of doing nothing.
