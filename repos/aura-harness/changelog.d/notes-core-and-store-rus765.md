### Notes: the core and the file store

##### Added

- `aura-core-notes`: the Notes app's data and pure logic, rebuilt from
  textcat. Note paths that can't leave their root, file kinds and line
  endings that round-trip, dated names renamed once from the first line,
  `#topic`/`@person`/`[[file]]` mentions and inert `@agent:` directives
  (with table-driven fixtures), the line Markdown scanner with the outline
  and live preview's hidden ranges, list and wrap commands, the sidekick's
  `str_replace`/`replace_all`/`append` edits, a line three-way merge and
  textcat's autosave schedule (`docs/notes.md`).
- `aura-store-notes`: the Notes app's files, rebuilt from textcat's
  `-fs`, `-workspace` and `-watch`. Roots whose paths can't lead out
  (symlinks included), atomic writes that keep line endings, dated new
  notes, rename and move that never overwrite, the lazy folder tree,
  Recent and content search, Aura's own trash with a 30-day purge, the
  `notify` watcher with an own-write filter, the in-memory entity index
  with backlinks (10,000 notes scan in about 0.4 s), and revisions in the
  snapshot store, 50 per note.
- `aura-store-db`: two sealed column families for Notes, `note_entities`
  (what Details holds about a person, topic, agent or file) and
  `note_chat_archive` (chats imported from textcat).
- `aura-store-shadow`: the Notes store copies `note_entities` (43) and
  `note_chat_archive` (44) to Postgres and verifies them; the archive's
  id rows aren't copied, and a moved note's chats replace their rows.
- `aura-store-notes-import`: reads textcat's `settings.json` (roots,
  editor and assistant settings), the inspector's fields and aliases in
  `entities.sqlite3`, and past chats in `chats.sqlite3` as read-only
  transcripts. Each database is copied with its WAL and the copy is read,
  so textcat's files are never written. The only crate with SQLite
  (`rusqlite`, bundled).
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
