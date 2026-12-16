### Notes tables

##### Added

- Migration `0005_notes.sql`: `note_libraries`, `note_files` and `note_objects`, each user's synced Notes for aura-api. Their policies bind the user as well as the org, so a shared org never shows one member's notes to another.
- `note_libraries`, `ensure_note_library`, `note_changes`, `commit_notes` (one library's commits run one at a time, a deletion stays as a tombstone) and the note object calls, including `sweep_note_objects`, which passes over any object a file names or a commit in flight holds.
