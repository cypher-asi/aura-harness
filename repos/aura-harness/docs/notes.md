# Notes

Notes is Aura's notes app, rebuilt from textcat. It sits in the dock right
of Home. The left panel lists your notes, the center is a Markdown editor
with live preview, and the right column is the sidekick: a chat with an
Aura agent about the note, and a Details tab. The plan it follows is
`.aura/plans/notes-rebuild-textcat-as-aura-s-native-notes-app_3b278387.plan.md`.

## Where it comes from

textcat is a Tauri 2 app (16 Rust crates, a React and CodeMirror 6
frontend, and a Next.js sync service). Notes keeps its behavior and its
limits and rebuilds them to this repo's rules. textcat's Rust was not
readable from where Notes was built, so its crates were rebuilt from a
survey of them (textcat HEAD `a1ca4a1`, read by EXP192), not copied:

| textcat | Notes |
|---|---|
| `textcat-types` | `aura-core-notes::file`, `::path` |
| `textcat-mentions` and its fixtures | `aura-core-notes::mentions`, `tests/fixtures/mentions/` |
| `textcat-autosave` (`scheduler.rs`) | `aura-core-notes::autosave` |
| `textcat-entities` (model, indexing rules) | `aura-core-notes::entities`, `aura-store-notes::index` |
| `textcat-fs`, `-workspace`, `-watch` | `aura-store-notes` |
| `textcat-sync` | `aura-store-notes::sync` |
| `textcat-settings`, `entities.sqlite3`, `chats.sqlite3` | read once by `aura-store-notes-import` |
| `textcat-ai`, `-secrets`, `-chats`, `-agents`, `-zos` | Aura's gateway, agents, vault and `aura-auth-zos` |

textcat is MIT, Copyright (c) its authors; so is this repo. textcat's
mention fixtures can be added to `tests/fixtures/mentions/` as they are:
the fixture shape is the same.

## Notes are files

A note is a plain `.md` file in a folder you added (a root). There is no
frontmatter and no sidecar file. Line endings and the final newline are
kept as the file had them; binary files open read-only. Notes opens
textcat's roots as they are, so both apps can share the same folders.

- **Paths.** `NotePath` is relative to its root, `/`-separated, with no
  empty, `.` or `..` component; `RootId` is Aura's name for a root.
  Every path from the UI, a tool or a watcher event is checked into these
  before it reaches the file system, and the store refuses any path that
  resolves outside its root through a symlink.
- **Names.** A new note is named with the day (`2026-12-09.md`, then
  `2026-12-09 2.md`) and renamed once from its first line with words; a
  name you chose is never changed.
- **Writes** are atomic: a `.aura-notes-*` temp file in the same folder,
  synced, then renamed over the note. The watcher ignores those and
  textcat's `.textcat-*` temp files.

## What Aura keeps beside the files

| What | Where | Keys |
|---|---|---|
| Details' fields for a person, topic, agent or file | `aura-store-db`, sealed CF `note_entities` | `e/{kind}/{canonical}` |
| Chats imported from textcat | `aura-store-db`, sealed CF `note_chat_archive` | `c/{root}:{path}\0{chat_id}`, `i/{chat_id}` |
| Revisions | `AURA_HOME/notes/revisions`: zstd blobs by hash, a JSON index per note | newest 50 per note |
| Trash | `AURA_HOME/notes-trash/<id>/`, the item and `entry.json` | purged after 30 days |

Mentions, backlinks and label search are an in-memory index rebuilt from
the files (`aura-store-notes::index`): a scan when Notes opens, then the
watcher. A file is read again only when its hash changed. A scan of
10,000 small notes takes about 0.4 s on a 4-core cloud machine, so no
disk cache is kept.

## Tags, mentions, links and directives

| Written | Means |
|---|---|
| `#topic`, `#[multi word]` | a topic |
| `@name`, `@[multi word]` | a person, or an agent when the name is one |
| `[[file]]`, `[[file|shown]]` | a link to a note |
| a line opening `@name:` | a directive to that agent: recorded, never run |

Code (inline or fenced) holds none. `#` and `@` count only after a
character that can't be in a word, so `a@b.com`, `C#` and `issue#4` are
plain text, and a `#` tag starts with a letter. Labels are matched by
their canonical form: trimmed, whitespace folded, lowercased; a link
target also drops `.md`.

## The editor's Markdown

`aura-core-notes::markdown` classes each line (heading, list item, task,
quote, fence, code, rule, table row, paragraph) and finds inline spans
(bold, italic, strike, code, `<u>` underline, links, wiki links, tags,
mentions). From those it gives the outline and the ranges live preview
hides: markers stay hidden even under the caret, the caret steps over
each hidden range as one unit, and a task's `- [ ] ` shows as a box.

The editing commands are textcat's: Enter continues a list or quote (and
ends it on an empty item), numbers after a new item move up, a paste into
a numbered list follows its numbers, a click toggles a task, and Ctrl+B,
Ctrl+I, Ctrl+U and Ctrl+E wrap the selection in `**`, `*`, `<u>` and
`` ` ``, or unwrap it. Each command is one `TextChange`: edits of the text
as it was, and the selection after, applied as one undo step.

## Saving and outside changes

The autosave schedule is textcat's: a write after 500 ms without typing,
at most 2 s after the first unsaved edit while typing goes on, and at
once when the note is left or the app quits. One write runs at a time.

When the file changes on disk (textcat, another editor, an agent's file
tools), the watcher reports it, and a change whose hash is the app's own
last write is ignored. Otherwise the file is merged with the editor's
unsaved text by a line-based three-way merge against the text both
started from. A clean merge applies by itself. A conflict (both sides
changed the same lines differently) stops writes and asks: keep yours, or
take the file's.

## The session's Notes service

`aura-app/src/notes/` runs Notes on a thread of its own, started with the
session's hub (`NotesHandle`). It owns the roots, each open note's live
text and save schedule, the watcher, the index, trash and revisions, and
the two Notes stores. UI requests (`UiEvent::Notes(NotesRequest)`),
watcher changes and the sidekick's tool calls arrive on one channel, so
they are handled in order; answers go back as `UiCommand::Notes(NotesUpdate)`
(`aura-ui/src/events/views/notes.rs`).

- **Live text.** The editor sends each change as edits; the service keeps
  its own copy and saves it on the autosave schedule, and on `Close`,
  `Flush`, a move or a trash. What the service changes in the text (a
  merged outside change, a sidekick edit, a restored revision, a settled
  conflict) goes back to the editor as edits with who made them.
- **Config.** `<data dir>/notes/config.json` holds the roots, the Notes
  area of Settings and the notes the sidekick may edit.
- **First run.** If textcat is on the computer, its roots are offered
  once; accepting opens them and imports Details' fields and past chats.
  Otherwise, and when declined, `~/Notes` is made the first root.
- **Startup.** Trash older than 30 days is purged. The watcher and the
  index scan start when Notes first comes to the front.

## The sidekick

The sidekick is a chat with an Aura agent about the note, on Aura's
models through the gateway, with no API key of its own. Each chat is an
instance of the built-in `sidekick` agent tied to its note.

- The note reaches the model only when attached (one click), in a
  `<file>` block cut at 64 KiB with a line saying what was cut, or read
  with `read_note`.
- "Let the sidekick edit this note" is off by default and saved per
  note. While it is off, `edit_note` is not offered at all.
- `edit_note` takes textcat's three operations, `str_replace` (exactly
  one match), `replace_all` and `append`, with no path. It refuses
  read-only and binary notes and notes over 64 KiB, and a turn stops
  after 8 tool rounds. A revision is taken first, and the edit lands in
  the editor as one undo step.

## Limits

| Limit | Value |
|---|---|
| Attach | 64 KiB |
| Edit | 64 KiB, before or after |
| Tool rounds per sidekick turn | 8 |
| Revisions per note | 50 |
| Revision while typing | at most every 10 minutes |
| Trash | 30 days |

## Decisions

The plan's decisions D1 to D13 hold. Decided while building:

- **Rebuilt, not copied.** textcat's source wasn't readable from where
  the core was built; the crates are written from the survey with the
  same behavior, and its fixtures can be added later.
- **Adjacent edits merge.** Changes to neighbouring lines on the two
  sides both land; only overlapping changes, or two insertions at one
  place, conflict.
