### Notes: the session's service and the sidekick

##### Added

- The session's Notes service (`aura-app/src/notes/`) and its UI API
  (`UiEvent::Notes`, `UiCommand::Notes`): roots, folders, Recent, search,
  Details, open notes' live text saved on textcat's schedule, outside
  changes merged or held as a conflict, rename from the first line,
  trash and the 30-day purge, revisions, and the first run's offer to
  open textcat's roots and import.
- The Notes sidekick: a built-in `sidekick` agent whose chats are tied
  to notes (`NotesRequest::NewChat`), with `read_note`, `search_notes`
  and `edit_note` (`aura-exec-tools::notes`) served by the Notes service
  for local and cloud chats. `edit_note` is offered only while the note's
  "Let the sidekick edit this note" is on, takes textcat's
  `str_replace`/`replace_all`/`append`, refuses read-only, binary and
  large notes, takes a revision first and reaches the editor as one
  change; a chat's turn makes at most 8 tool rounds. `task` and `assign`
  never hand the sidekick work.
- `aura-store-notes::sync`: `textcat-sync` rebuilt over a `SyncCloud`
  trait: the three-way `reconcile::decide`, conflict copies named
  `name (conflict <device> <date>).ext`, cloud deletions to the trash,
  hash-checked uploads and deletes, and textcat's 5 s / 60 s polling;
  tested against a fake cloud. The client for textcat's cloud service
  waits for its API contract.
- Notes in the terminal: a dock app right of Home (Alt+Shift+N,
  `/notes`) whose left panel lists search, Recent, each root's folder
  tree and the people, topics and agents the notes mention, and whose
  main panel shows the note open with its save state. Keys make, rename,
  move, trash and restore notes and folders, answer textcat's offer and
  settle a conflict. The dock packs its icons closer when the left column
  is too narrow for all five.
- The Notes editor in the terminal: the note open in `zui::kit::TextArea`
  with live preview (markers hidden, task boxes a click ticks;
  Ctrl+Shift+M for the source), list continuation, paste renumbering,
  Ctrl+B/I/U/E, pointer selection, and every edit sent to the session.
- The sidekick column in the terminal's Notes: Ctrl+K opens or starts
  the note's chat, drawn beside the note with a line to type in (Ctrl+T
  attaches the note, Ctrl+E flips the edit switch); Ctrl+D shows DETAILS
  with the outline and revisions (Ctrl+R restores the newest). Home's
  agent comes back when Notes is left.
- Notes' keys in the help (Alt+Shift+N, `/notes`, the list's letters,
  Ctrl+K and Ctrl+D), and a measurement of typing into a large note.
