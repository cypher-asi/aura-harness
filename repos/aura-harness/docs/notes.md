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
survey of them (textcat HEAD `a1ca4a1`, read by EXP192), not copied.
Sync has since been checked against `textcat-sync`'s source (see
"Checked against textcat and its live cloud"):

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

## In the terminal

Notes is the dock's second app, right of Home (`ShellApp::Notes`, the
file icon, Alt+Shift+N, `/notes`). Its left panel is NOTES: a search
row, then Recent, each root's folder tree (read a folder at a time as it
opens) and People, Topics and Agents; a search shows the notes whose name
or text holds it, the tags and people it names, and a row making a note
of that name. The main panel shows the note open, titled with its name
and whether it is saved, changed on disk or deleted.

Keys in the list: Up/Down (`k`/`j`) pick, Enter or Right opens, Left
folds, `/` searches, `n` makes a note where the pick is, `N` a folder,
`r` renames, `m` moves (`root:folder`), Delete trashes and `z` brings the
last trashed back, `s` on a root turns its sync on or off (see Sync), Tab
goes to the note, Esc goes Home. In a conflict,
`K` keeps yours and `T` takes the file's. Leaving Notes saves every note.

The dock packs its cells two columns apart when the left column is too
narrow for all five three apart.

The note is edited in `zui::kit::TextArea` (`repos/zui`), the kit's
multi-line editor: soft wrap, undo with typing joined into one step,
find, and decorations its owner lays over the text. Notes lays the note's
Markdown over it (`app/notes/preview.rs`): spans for headings, emphasis,
code, links, tags and mentions, and in live preview the markers hidden,
the caret stepping over each whole, a task's `- [ ] ` shown as a box a
click ticks. Ctrl+Shift+M shows the source. Enter continues a list, a
paste into a numbered list follows its numbers, and Ctrl+B, Ctrl+I,
Ctrl+U and Ctrl+E wrap the selection. Every edit goes to the session as
`NotesRequest::Edited`; the session's own changes come back as one step.
The caret is a block over the char under it, so it moves nothing.

Typing into a 700 KB note costs about 31 ms a keystroke in a release
build (the edit, the Markdown laid over the whole text again, the rows
wrapped), and a frame about 6 ms (`typing_in_a_one_mebibyte_note`,
ignored, in `app/notes/tests.rs`). Notes of usual size cost well under a
millisecond. Laying Markdown over the rows on screen only is the next
step if large notes matter.

### Typing through an input method

On the desktop the note's editor, the search row and a name field take
an input method (IME), as the chat's input does
(`docs/desktop-native-chat-ime.md`). While one of them has the keys the
window allows the input method and puts its candidate window under the
caret's cell (`App::text_caret`). What is being composed is drawn at the
caret, inside the text and wrapping with it, underlined in the accent,
with the caret at the composition's own caret; it replaces a selection
only on screen. It is in no undo step, no autosave and nothing the
session hears until the input method commits it, which types it as keys
(`app/notes/ime.rs`, `renderer/shell/note_editor.rs`). Markers typed
inside a composition stay shown. A dead key is a one-character
composition, so `´` shows until `e` makes it `é`. The editor measures
chars by the cells a terminal gives them, so CJK text takes two cells a
char, as it shows.

### The sidekick column

Right of the note, when the main column is 70 columns or wider, the
sidekick column shows SIDEKICK or DETAILS (Ctrl+D). Ctrl+K opens the
note's last chat or starts one (`NotesRequest::NewChat`); the chat's
agent becomes the agent on screen, its conversation drawn as the Chat
panel draws it, with the chat's own input box under it: typing,
editing, history, paste and attachments work as in Home's chat, Enter
sends, Ctrl+T attaches the note to the next message, Ctrl+E flips "Let
the sidekick edit this note", Esc or Tab go back to the note. The box's
bottom edge says what the next message carries. The draft is the chat
agent's own, so Home's draft isn't in it. On the desktop, which hosts
the chat, the window draws the column's conversation and its input box
natively, as it draws Home's chat: Inter text, the native caret and
selection, and an input method composing in the box. The wheel, links
and folds in the column are the chat's. The agent Home showed comes
back when Notes is left. A sidekick's edit lands in the editor as one
undo step. DETAILS shows the note's file, the switch, the newest
revisions (Ctrl+R puts the newest back) and the outline; chats imported
from textcat are listed under FROM TEXTCAT.

### The selection toolbar, drag to move and sending to a channel

- **Selection toolbar.** While text is selected in the note (the keys
  in it, nothing being composed) a row of buttons floats over the
  selection's first row, or under its last when the first is the
  editor's top row: `B`, `I`, `U` and `</>` (as Ctrl+B, Ctrl+I, Ctrl+U
  and Ctrl+E, one undo step each), `Copy`, and `Ask`, which opens the
  note's sidekick with the selection quoted in its input box (a chat
  still starting takes the quote once it shows). It is drawn in the
  editor's cells through zui, so the terminal and the desktop share it
  (`app/notes/toolbar.rs`).
- **Drag to move.** Press a note or folder in the list and drag it onto
  a folder, a root, or a note (for that note's folder); the row it
  would land in is lit and says "move here", and letting go there sends
  `NotesRequest::Move`. A note can't go into itself or where it already
  is. A press that doesn't leave its row works the row on release, as a
  click did on press before; Esc or letting go elsewhere drops the drag
  (`app/notes/drag.rs`).
- **Send to channel.** `c` in the list, or Ctrl+Shift+S anywhere in
  Notes, asks in the search row which channel the note open goes to:
  typing narrows the channels by slug or title, Tab steps to the next,
  Enter sends it as a message to the channel's coordinator, so it shows
  in the channel's chat ("Shared from Notes: name" and the note as a
  `<file>` block, cut at 64 KiB as an attachment is); Esc drops it
  (`app/notes/send.rs`).

### The sidekick's edit, previewed while it streams

While the note's chat is on screen and its sidekick's `edit_note` call
streams in, the editor shows what the call will do as soon as its
arguments say enough (`aura_core_notes::edit_preview`, a lenient reader
of the partial JSON): the text it takes out struck through and faint,
what it puts in after it in green. A `str_replace` shows once its
anchor (or what has come of it) occurs exactly once; a `replace_all`
once its anchor is whole; an `append` at the end at once. The ghost is a
copy of the editor, as a composition is: no undo step, no autosave,
nothing the session hears. It goes when the call finishes, and the edit
itself then lands from the session as one undo step. It shows only
while the note's switch lets the sidekick edit it and the note may be
changed (`app/notes/ghost.rs`).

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
instance of the built-in `sidekick` agent (`aura-engine-registry`'s
`definitions/sidekick.md`) tied to its note.

- **Chats.** `NotesRequest::NewChat(note)` starts an instance (the event
  loop's `start_instance`) and the service ties it to the note
  (`ChatStarted`). The ties live in `config.json`; they follow a renamed or
  moved note. `task` and `assign` never hand the sidekick work
  (`AgentDefinition::takes_work`).
- **Tools.** `read_note`, `search_notes` and `edit_note`
  (`aura-exec-tools::notes`) run against a `NoteKeeper`: the session's
  Notes service, through the hub, for a local kernel (`HubNotes`) and for
  a cloud one (the hub tools of `channels/surface/tool.rs`). Only a chat
  tied to a note gets them (`notes::fit_turn`), and `edit_note` only while
  the note's switch is on.
- **Context.** Each turn of a chat starts with a line naming its note and
  whether it may edit it. The note itself reaches the model only when
  attached (one click: `aura_core_notes::attach`, a `<file>` block cut at
  64 KiB with a line saying what was cut) or read with `read_note`.
- **Edits.** `edit_note` takes textcat's three operations,
  `str_replace` (exactly one match), `replace_all` and `append`, with no
  path. It refuses read-only and binary notes and notes over 64 KiB. A
  revision is taken first, and the edit reaches the editor as one
  `Changed { by: Sidekick }`, one undo step. The switch is the user's
  consent, so the edit doesn't ask again unless the approval level is
  Strict.
- **Limits.** A chat's turn makes at most 8 tool rounds (its agent loop's
  `max_iterations` is cut to 9: one call per round and one for the reply).
  textcat's `max_tokens` cap is kept in the Notes settings; the reply
  length follows Aura's model limits.

## Sync

Notes syncs a folder with textcat's cloud, so a folder shared with
textcat on another device syncs from Aura too. Sync is off for every
root until it is switched on.

- **The switch.** `s` on a root in the list asks for a library name
  (the folder's, by default) and sends `NotesRequest::SetSync`. Notes
  then uses the library with that name, or makes it when there is none,
  since textcat matches libraries to folders by name. `s` again sends
  `StopSync`: the files and the cloud library both stay. The root's row
  shows its state (`NotesUpdate::Sync`): linking, synced, offline, sign
  in to sync, folder missing, library deleted or the failure. The
  config keeps each synced root's library and this device's id
  (24 random hex characters).
- **Sign-in.** Sync signs in with the user's zOS account. It reuses the
  zOS session Aura already holds in its vault (sealed store or OS
  keychain); the event loop hands that token to Notes when Notes opens,
  when a root is switched on, and on every sign-in and sign-out. Without
  a session, `s` goes Home and asks for the email and password (Aura's
  zOS sign-in, so it signs Aura in too). A 401 pauses every root's sync
  until the token changes. The token is never logged.
- **Where it runs.** A `notes-sync` thread owned by the Notes service
  (`aura-app/src/notes/sync/`). Each root's state is kept in
  `<data dir>/notes/sync/<root>.json`. Downloads are written straight
  to disk, and the watcher merges them into an open note like any
  outside change.

`aura-store-notes::sync` runs textcat's pass for one root
(`sync_root`):

1. **Pull.** Read the changes feed, in full from 0 when the cursor is 0
   or the last full read is over 10 minutes old, else from the cursor,
   keeping the newest entry per path. In a full read a path not listed
   has no row; in an incremental read it is still at its base.
2. **Scan.** Walk the folder as textcat walks it: dot-files, temp files
   and folders named `node_modules`, `target` or `.git` are never walked,
   and a file over 25 MiB is never read. Hash (SHA-256) only files whose
   size or mtime differs from their base. A missing root folder skips the
   library, and an unreadable file or folder is left alone, so neither
   ever reads as deleted. So is a path that is on disk but not walked: a
   dot-file the cloud sent is written once and then left alone, never
   deleted from the cloud. A file over the limit is failed on this device
   ("over the cloud's limit"), without a rerun, and never gets a
   conflict copy.
3. **Decide** (`decide::decide`). This device changed a path when its
   hash differs from the base's; the cloud did when its version differs.
   One side's change goes to the other, a tombstone moves the file to
   the trash, the same content on both sides is adopted, an edit beats a
   delete, and a base with no cloud row is forgotten so the path goes up
   as new.
4. **Receive.** Fetch objects through download-urls, 6 GETs at once,
   each checked against its hash. A file is written atomically only if
   its size and mtime still match the scan. A tombstone moves the file
   to the Notes trash and never deletes it. On a conflict, this device's
   file keeps its path and the cloud's is written beside it as `<stem>
   (conflict <device> <YYYY-MM-DD HHMM>)<.ext>` (UTC), with `<device>
   2`, `3`... when that name is taken. The device name (the hostname) is
   cleaned as textcat cleans it: control characters and `/ \ : ( )`
   dropped, at most 40 characters, trimmed, `device` when empty.
5. **Send.** Announce objects through upload-urls in batches of 200, and
   PUT the ones the cloud lacks, 6 at once, re-hashing each file first.
   Then commit every upload and delete in batches of 200, each naming
   its base's version. A conflict's own file is committed in the same
   pass over the cloud's version; its copy goes up on the next.
6. **Keep the cursor** as the highest one read, and the time of a full
   read.

Anything left behind (a conflict, `missing_object`, a failed transfer,
a file that changed mid-pass) reruns the pass after 250 ms.

The HTTP client is `sync::http::HttpCloud`. It uses reqwest with a
current-thread runtime of its own, because the engine is blocking on its
thread. Every `/api/v1` call carries the bearer and `x-textcat-device`,
and Blob URLs get neither. Upload headers are passed on as given, and
error texts drop URLs, since Blob URLs carry signatures. The base URL is
`TEXTCAT_CLOUD_API_URL` with trailing slashes trimmed, else
`https://textcat-cloud.vercel.app`.

`sync::stub::StubCloud` keeps the same contract in memory for tests, on
localhost. It checks the bearer, paths, hashes and names, versions and
tombstones, the global seq and paging, upload announcements and sizes,
the 25 MiB limit and the quota. No test in CI calls the live service.

The live tests in `tests/it/cloud/live/` run the same passes against
the real cloud, in a library made for the run (`aura-sync-test-<16
hex>`) and deleted after it, with folders in temp directories. They are
ignored, and pass at once without a token:

```sh
AURA_NOTES_LIVE_TOKEN=$(secret-tool lookup service aura username credentials \
  | python3 -c 'import sys,json; print(json.load(sys.stdin)["access_token"])') \
cargo test -p aura-store-notes --test it cloud::live:: -- --ignored --test-threads=1
```

### textcat's cloud contract

There is no written spec: the service's route handlers are the contract,
as EXP194 read them. `sync::api` holds what is known.

- Every `/api/v1` response, errors included, is `application/json` with
  `cache-control: private, no-store`. There are no ETag, Last-Modified,
  Retry-After, rate-limit or CORS headers, and no 429: the server has no
  rate limits.
- An error body is `{code, message}`. The client matches on the status
  and the code; the message is only shown.
- Limits: 200 items per request, 1000 entries per changes page,
  26214400 bytes per object (a larger file fails on this device without
  a request), and a quota of 512 MiB by default.
- `conflict` and `missing_object` are per-entry results inside a 200,
  not errors. Blob PUT/GET failures are not in the error format.
- Timeouts are 10 s to connect and 300 s per request, with 6 transfers
  at once.

| Response | `CloudError` | Next pass |
|---|---|---|
| 401 `unauthorized` | `SignedOut` | none until the user signs in again |
| 404 on a library route | `LibraryGone` | none for that root |
| 502, 503 `upstream`, 504, no connection, a timeout | `Offline` | max(30 s, the poll interval) |
| 400, 409, 413, 500, any other status | `Refused` | the poll interval, the error shown |
| `conflict`, `missing_object`, 404 from download-urls, a failed or mismatched Blob transfer | `Changed`, `MissingObject`, `Transfer` | 250 ms |

`SignedOut`, `LibraryGone` and `Offline` end the pass at once, since
every further call would fail the same way; the paths settled before it
keep their synced state. Any other failure fails only its path, and the
pass goes on.

### Checked against textcat and its live cloud

Sync was compared with `textcat-sync`'s own source (textcat `a1ca4a1`)
and the cloud's route handlers on 2026-12-09:

- The wire bodies, error codes, limits and status classes match, and
  `decide::decide` answers as textcat's `reconcile::decide` in every
  case. Three differences were fixed: the folders the scan skips, files
  over 25 MiB (never read, left alone), and the cleaning of the device
  name in conflict copies.
- **The zOS token lasts about a year** (366 days, from its JWT's `iat`
  and `exp`) and nothing refreshes it. The cloud checks it against zOS
  (`/api/users/current`), caching each answer for 5 minutes. When zOS
  refuses it (expired or revoked), every call answers 401
  `unauthorized`: sync shows "sign in to sync" and waits for a new
  sign-in, as textcat does.
- **A zOS outage is not a sign-out.** Seen live on 2026-12-09, while
  zOS was in maintenance: every `/api/v1` call, with a real token or a
  garbage one, answered 503 `upstream` "ZOS could not check your
  sign-in (503)". Sync reads that as offline and tries again after
  max(30 s, the poll interval).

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
- **The composition is drawn by Notes, not the kit.** zui's `TextArea`
  has no preedit of its own; the renderer draws a copy of the editor
  with the composition put in at the caret, so wrapping, concealment and
  the caret behave as for typed text, and the note itself never holds
  it. The underline is a zui run drawn over those cells, since the kit's
  styles set no marks.
- **The sidekick types in the chat's own input box.** Notes' stand-in
  line (a string drawn in cells) is gone: the column draws the App's
  input box under the conversation, so the desktop's native chat view
  draws both, IME and attachments included, and no second editor of
  messages is kept. Notes keeps only Esc/Tab, Ctrl+E, Ctrl+T and Enter.
- **The streaming preview reads partial JSON leniently, in core.**
  `edit_preview` decodes each string argument as far as it has come and
  stops at the first broken token; no JSON crate is added to the core.
  A preview that can't tell yet (no command, an ambiguous anchor) shows
  nothing rather than guessing.
- **A press on a list row acts on release.** Drag to move needs the
  press to wait, so a click on a note or folder works it when the
  button comes up, not when it goes down; other rows are unchanged.
- **Send to channel posts to the coordinator's chat.** The channel's
  chat is its coordinator's, so the note goes as a user message to the
  coordinator, carrying the note as a `<file>` block, rather than a new
  kind of channel post. Only the note open can be sent: the list holds
  no note's text.
- **Toolbar, ghost and composition draw marks over the kit's cells.**
  zui's stylesheet has no underline or strike, so the renderer draws
  those stretches again as zui runs carrying the marks, leaving their
  colours as painted.
- **Adjacent edits merge.** Changes to neighbouring lines on the two
  sides both land; only overlapping changes, or two insertions at one
  place, conflict.
- **Sync retries like textcat.** No request is retried on its own, and
  there is no per-request exponential backoff (the interim rule this
  replaces). A failure reruns the whole pass, which is idempotent, after
  the delay its class picks in the table under Sync, so Aura and textcat
  load the shared cloud the same way.
- **A refused path doesn't stop the pass.** textcat's handlers don't say
  whether a 400, 409, 413 or 500 on one file should end a pass; Notes
  fails only that path, so one bad file can't hold up the rest.
- **Conflict copies are textcat's, without duplicates.** They follow
  textcat's naming exactly. A name already holding the same bytes is
  reused rather than adding `<device> 2`, so a pass cut short after
  writing the copy doesn't make a second one.
- **Sync signs in as Aura does.** It reuses Aura's zOS session from the
  vault, and asks for the email and password through Aura's own zOS
  sign-in when there is none. Because of that, `TEXTCAT_ZOS_API_URL`
  isn't read: the token must come from the zOS Aura signs in to.
- **The Notes trash stands in for the OS trash.** A file the cloud
  deleted goes to the Notes trash, where it can be restored for 30 days.
  If that move fails, the file stays and the pass is tried again.
- **A download left behind holds the cursor.** textcat always moves
  the cursor. Notes keeps it while a download, trash or copy is left
  behind, so the rerun's incremental feed still carries that entry
  instead of waiting for the next full read.
- **Notes counts as in front for a minute after its last request**,
  which picks the 5 s poll over the 60 s one.
