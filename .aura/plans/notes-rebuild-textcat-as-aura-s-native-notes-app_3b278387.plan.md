---
name: 'Notes: rebuild textcat as Aura''s native notes app'
overview: 'Add a Notes app to the dock, right of Home. The left panel is textcat''s explorer: every note across your folders, search, and People, Topics and Agents. The center is textcat''s Markdown editor with live preview, rebuilt as a zui component, and the right column is the sidekick (chat with an Aura agent, plus Details). Notes stay plain .md files on disk, textcat''s Rust core is ported into Aura crates and lands first, and the UI follows RUS764''s zui refactor.'
created_at: 2026-12-09T06:16:12Z
updated_at: 2026-12-09T06:45:37Z
author: ea661ef22d44c453a74d1f93f95bc72569d0e98c005c66b836c257971e4f6786
model: claude/claude-opus-5-5
machine: aura-rus765-ea66
todos:
- id: p1-core
  content: Create crates/core/aura-core-notes porting textcat-types, -mentions (with fixtures), -autosave and the entity model, plus scanner, editing commands, edit ops, 3-way merge, docs/notes.md, tests
  status: pending
  phase: Core (can start now)
- id: p2-store
  content: 'Create crates/store/aura-store-notes porting textcat-fs, -workspace, -watch: roots, lazy tree, atomic writes, trash, watcher, index, revisions, note_entities, tests'
  status: pending
  phase: Core (can start now)
- id: p3-shadow
  content: 'Postgres copy of note_entities and note_chat_archive (codes 43, 44): aura-db codes, aura-store-shadow module, postgres-stores.md rows, live tests'
  status: pending
  phase: Core (can start now)
- id: p6-import-export
  content: 'Create crates/store/aura-store-notes-import (rusqlite bundled): textcat settings, entity metadata and chats, with fixture tests'
  status: pending
  phase: Core (can start now)
- id: p4-session-api
  content: 'NotesRequest/NotesUpdate in aura-ui and aura-app event_loop/notes: live text, watcher, merge and conflict, purge, first-run textcat offer, tests'
  status: pending
  phase: Core (can start now)
- id: p5-tools-sidekick
  content: Note tools over NoteKeeper, hub route, sidekick.md, chat instances tied to notes, per-note edit switch, limits, tests incl. mock-model edit end to end
  status: pending
  phase: Core (can start now)
- id: p7-sync
  content: Port textcat-sync into aura-store-notes::sync with zOS sign-in via aura-auth-zos, per-root opt-in, tests against a fake cloud
  status: pending
  phase: Core (can start now)
- id: u1-text-area
  content: 'After zui phase 3: zui::kit::TextArea with concealed ranges, widgets, transactions, wrap, scroll, find, tests; reviewed with RUS764'
  status: pending
  phase: UI (after zui phases 1-3)
- id: u2-shell-list
  content: ShellApp::Notes right of Home, left panel (search, Recent, root trees, People/Topics/Agents, actions), read-only center, goldens
  status: pending
  phase: UI (after zui phases 1-3)
- id: u3-editor
  content: 'Editor: source mode then live preview with Ctrl+Shift+M, editing commands, autosave indicator, conflict prompt, desktop IME, tests and goldens'
  status: pending
  phase: UI (after zui phases 1-3)
- id: u4-sidekick
  content: Right column CHAT (roster, attach, edit switch) and DETAILS (inspector, backlinks, revisions), Home restored on leave, live edits, tests
  status: pending
  phase: UI (after zui phases 1-3)
- id: u5-polish
  content: Selection toolbar, drag to move, streaming edit preview, send to channel, help and shortcuts, 1 MiB typing performance check
  status: pending
  phase: UI (after zui phases 1-3)
---

# Notes: rebuild textcat as Aura's native notes app

Add a Notes app to the dock, right of Home. The left panel is textcat's explorer: every note across your folders, search, and People, Topics and Agents. The center is textcat's Markdown editor with live preview, rebuilt as a zui component, and the right column is the sidekick (chat with an Aura agent, plus Details). Notes stay plain .md files on disk, textcat's Rust core is ported into Aura crates and lands first, and the UI follows RUS764's zui refactor.

## Todos

- [ ] Create crates/core/aura-core-notes porting textcat-types, -mentions (with fixtures), -autosave and the entity model, plus scanner, editing commands, edit ops, 3-way merge, docs/notes.md, tests
- [ ] Create crates/store/aura-store-notes porting textcat-fs, -workspace, -watch: roots, lazy tree, atomic writes, trash, watcher, index, revisions, note_entities, tests
- [ ] Postgres copy of note_entities and note_chat_archive (codes 43, 44): aura-db codes, aura-store-shadow module, postgres-stores.md rows, live tests
- [ ] Create crates/store/aura-store-notes-import (rusqlite bundled): textcat settings, entity metadata and chats, with fixture tests
- [ ] NotesRequest/NotesUpdate in aura-ui and aura-app event_loop/notes: live text, watcher, merge and conflict, purge, first-run textcat offer, tests
- [ ] Note tools over NoteKeeper, hub route, sidekick.md, chat instances tied to notes, per-note edit switch, limits, tests incl. mock-model edit end to end
- [ ] Port textcat-sync into aura-store-notes::sync with zOS sign-in via aura-auth-zos, per-root opt-in, tests against a fake cloud
- [ ] After zui phase 3: zui::kit::TextArea with concealed ranges, widgets, transactions, wrap, scroll, find, tests; reviewed with RUS764
- [ ] ShellApp::Notes right of Home, left panel (search, Recent, root trees, People/Topics/Agents, actions), read-only center, goldens
- [ ] Editor: source mode then live preview with Ctrl+Shift+M, editing commands, autosave indicator, conflict prompt, desktop IME, tests and goldens
- [ ] Right column CHAT (roster, attach, edit switch) and DETAILS (inspector, backlinks, revisions), Home restored on leave, live edits, tests
- [ ] Selection toolbar, drag to move, streaming edit preview, send to channel, help and shortcuts, 1 MiB typing performance check

<!-- end of generated header: edit below -->

## Where this plan comes from

This plan is checked against EXP192's full survey of textcat. EXP192 read it locally at `/home/n3o/code/textcat`, HEAD `a1ca4a1`, in three parts: features and the editor; data model, sync and AI; and what is hard to rebuild natively. Nothing has been built yet. Each choice below is my recommendation and is listed again under Decisions, where you can change it.

## What textcat is, and what Notes keeps

textcat is a Tauri 2 app:
- 16 Rust library crates that don't depend on Tauri, plus `src-tauri`;
- a React 19 frontend with CodeMirror 6;
- a separate Next.js sync service on Vercel (`cloud/`).

The core that Notes keeps, changes or drops:

| Area | textcat | In Aura's Notes |
|---|---|---|
| Notes | Plain `.md` files with no frontmatter or sidecar. `FileMeta` holds the kind (Markdown, plain text, code, binary), line ending, trailing newline and read-only flag. A new note is named with today's date and renamed once from its first line | **Kept as is.** Line endings are preserved, and binary files open read-only. |
| Folders | Real directories under several roots, listed in `~/.config/textcat/settings.json` | **Kept.** Notes opens your textcat roots, so the same files serve both apps. |
| List | A lazy folder tree with drag-to-move, and sections for People, Topics and Agents. No flat list of all notes | **Kept, plus a Recent section,** for the list of all your notes you asked for. |
| Search | File names and entity labels, with `+` to create. No content search | **Kept, plus content search.** |
| Tags and links | `#topic`, `#[multi word]`, `@person`, `@agent`, `[[file]]` links, and `@x:` directives that are recorded but never run | **Kept,** ported from `textcat-mentions` with its shared test fixtures. Directives stay inert. |
| Entities | `entities.sqlite3`, a cache rebuildable from the notes, except for the metadata edited in the inspector | **Changed.** The index is held in memory. The edited metadata moves to a small Aura store and is imported once. |
| Editor | Live preview with markers hidden even under the caret, and Ctrl+Shift+M for raw source. Selection toolbar, task checkboxes, list continuation, paste renumbering, `<u>` for underline, a tables grid. Undo and find are CodeMirror's | **Kept, rebuilt** as a zui component. The tables grid and the toolbar come later. |
| Autosave | A write after 500 ms idle, or at least every 2 s while typing. Atomic temp-file-then-rename writes. Outside changes are watched, own writes are filtered by hash, and a change during unsaved edits stops writes and asks | **Kept,** ported. A clean three-way merge now applies by itself; only a real conflict asks. |
| Right panel | Chat and Details tabs. Details is the entity inspector: fields, backlinks, directives | **Kept** as the right column. |
| Sidekick | Per-note Anthropic chats in `chats.sqlite3` with your own API key. Editing is behind a per-file switch | **Changed** to Aura agents on Aura's models. The behavior is kept; see the sidekick section. |
| Sync | Opt-in per root through ZOS sign-in, to textcat's `cloud/` | **Kept,** by porting `textcat-sync` against the same cloud, opt-in per root, as a non-UI phase. |
| Settings | Theme; font size 15, tab size 4, Markdown mode, toolbar, panel widths; model, `max_tokens` 4096, edit permission | **Kept** as a Notes area in Settings. The theme and model become Aura's own. |
| Export | PDF through the webview's print, DOCX through a JS library | **Not in v1.** Both need native replacements. |
| Sheets, PDF drawing, canvas | Out of textcat's scope | **Dropped.** |

## Decision: port textcat's crates into Aura crates

I weighed three ways to reuse textcat's Rust:

- **A path dependency on `../textcat`.** Rejected. That folder exists only on your computer, so the merge queue, CI and cloud agents couldn't build it.
- **Vendoring all of textcat** as `repos/textcat`, the way aura-gateway came in. Rejected. About half the crates are ones Aura replaces (AI, secrets, chats, ZOS, sheets, PDF), and the dependencies don't line up: textcat uses reqwest 0.13, while the harness uses 0.12. Vendored crates would also have to pass Aura's rules (500-line files, 50-line functions, clippy `-D warnings`, tests in `tests/it/`), which means either exemptions or rewrites, with two copies drifting apart.
- **Porting: recommended.** Copy each crate we keep, file by file, with its tests, into the Aura crates below. The algorithms stay. Errors, newtypes, `tracing`, no `unwrap`, the size limits and the toolchain become Aura's: textcat's 1.82 code builds on the harness's 1.88. Both projects are MIT. `docs/notes.md` records the source commit and textcat's copyright, and each ported file names its origin in its header. textcat itself is untouched and keeps working during the move.

| textcat crate | Fate | Goes to |
|---|---|---|
| `textcat-types` | Ported: `FileMeta`, `FileBody`, kinds and line endings | `aura-core-notes` |
| `textcat-mentions` | Ported, with `fixtures/*.json` as table-driven tests. Only the Rust copy of the grammar is needed | `aura-core-notes::mentions` |
| `textcat-autosave` | Ported: `scheduler.rs` as a pure state machine on an injected clock | `aura-core-notes::autosave` |
| `textcat-entities` | Model and indexing rules ported. FTS5 and SQLite replaced by an in-memory index | `aura-core-notes::entities`, `aura-store-notes::index` |
| `textcat-fs`, `textcat-workspace`, `textcat-watch` | Ported: atomic writes, roots and the lazy tree, the watcher and its own-write filter | `aura-store-notes` |
| `textcat-sync` | Ported: the pure `reconcile::decide`, the client on reqwest 0.12, conflict copies, polling | `aura-store-notes::sync` |
| `textcat-zos` | Replaced: Aura already signs in to zOS | `aura-auth-zos` |
| `textcat-settings` | Mapped. Its file is read once, for your roots and editor settings | Notes area of Settings |
| `textcat-ai`, `textcat-secrets` | Dropped | Aura's gateway, model picker and vault |
| `textcat-chats` | Dropped. Existing chats are imported once as read-only transcripts | Aura agents |
| `textcat-agents` | Dropped: it is unused in textcat | - |
| `textcat-sheets`, `textcat-pdf` | Dropped | - |

## Decision: .md files on disk are the source of truth

Notes reads and writes plain `.md` files in folders you choose, as textcat does. Aura's stores hold only what can't live in the files. Why:

- **No migration.** Notes opens your textcat roots as they are, so nothing is converted, and textcat and Aura can share the same folders while you switch over.
- **textcat's features need files.** Folders are directories, `[[file]]` links are paths, outside edits are watched, and sync works per path.
- **Your notes stay readable by anything:** git, other editors, and every Aura agent's file tools.
- **The cost:** files aren't encrypted at rest, as they aren't today.

What Aura's storage adds:

- **Entity metadata.** The fields you edit in Details, which textcat keeps in `entities.sqlite3`, go into one sealed column family, `note_entities`, keyed by kind and canonical label. Everything else in that database (mentions, backlinks, label search) is rebuilt from the files into an in-memory index. The index is built by a scan when Notes opens, off the async threads, and kept current by the watcher; a file is indexed again only when its hash changes, as in textcat.
- **Revisions.** A copy of a note is taken before every sidekick edit and before a restore, and at most every 10 minutes while typing. Copies go into the content-addressed snapshot store (`aura-store-snapshot`), with an index per note. The newest 50 per note are kept.
- **Imported chats.** Read-only transcripts, keyed by note path, in a sealed column family, `note_chat_archive`.
- **The Postgres copy.** `note_entities` and `note_chat_archive` are copied to Postgres like every store (`docs/postgres-stores.md`), at codes 43 and 44 in `aura-db/src/codes.rs`. Note files are not copied there; they travel through sync instead.
- **Trash.** A trashed note moves to `AURA_HOME/notes-trash/` with where it came from, can be restored from Recently deleted, and is purged after 30 days.

## Sync

`textcat-sync` is ported as it is and talks to textcat's existing cloud:
- it is opt-in per root, after zOS sign-in through `aura-auth-zos`;
- each root is a cloud "library", and `reconcile::decide` settles each path from three states: this device, last synced, and cloud;
- conflicts are saved as `name (conflict <device> <date>).md`, and remote deletions go to the trash;
- it polls every 5 s while Notes is in front and every 60 s otherwise.

So Aura and textcat on other devices stay in sync from day one, and Aura adds no sync protocol of its own.

The cloud service (`cloud/`, Next.js on Vercel) stays where it is deployed. Moving it into the monorepo, or onto Aura's Postgres, is its own later decision (D12).

## Where Notes lives in the repo

| Piece | Where | What it holds |
|---|---|---|
| Domain | **new** `crates/core/aura-core-notes` | `NotePath` and `RootId` newtypes, validated at the boundary (inside a root, no `..`). File meta, kinds and naming. A line-based Markdown scanner for styling, the outline and live-preview concealment. Mentions and directives, and the entity model. Editing commands (list continuation, paste renumbering, task toggle, wrapping in `**`, `*`, `<u>`). textcat's `edit_file` operations (`str_replace`, `replace_all`, `append`). A line-based three-way merge, and the autosave scheduler. Pure: no IO, no tokio. |
| Files and sync | **new** `crates/store/aura-store-notes` | Roots, the lazy tree, atomic writes (`.aura-notes-*` temp files; the watcher ignores textcat's `.textcat-*` ones too), create, rename, move and trash, the watcher, the index, revisions, the `note_entities` store and the sync client. New dependency: `notify` for the watcher, which `textcat-watch` uses and the standard library can't replace. |
| textcat import | **new** `crates/store/aura-store-notes-import` | A one-time reader for textcat's `settings.json`, `entities.sqlite3` and `chats.sqlite3`. It is the only crate with `rusqlite` (0.40, `bundled`), so SQLite's C build stays out of every other crate. |
| Postgres copy | `aura-store-shadow/src/domains/stores/notes.rs` | The shadow store for codes 43 and 44. |
| UI API | `aura-ui/src/events/views/notes.rs` | `NotesRequest` and `NotesUpdate`, one nested variant each in `UiEvent` and `UiCommand`. |
| Session | `aura-app/src/event_loop/notes/` | Serves the requests, holds each open note's live text, runs the watcher and the outside-change merge, sync, the sidekick wiring and `NoteKeeper`. |
| Agent tools | `aura-exec-tools/src/notes/` | `read_note`, `search_notes` and `edit_note` over a `NoteKeeper` trait, the same pattern as `MemoryKeeper`. They run on the hub, so a sidekick placed in the cloud still reaches your local files. |
| Sidekick | `aura-engine-registry/src/definitions/sidekick.md` | A built-in permanent agent, with textcat's short prompt and its file-control prompt ported. |
| UI | `repos/zui/src/kit/text_area/`; `aura-ui-widgets/src/components/notes/`; `aura-ui-terminal/src/app/notes/` and `renderer/notes/`; `aura-desktop` | The kit editor; the Notes rows and Details views; the app's state, keys and drawing; native text painting and IME on the desktop. |
| Docs | `docs/notes.md` | The design, the decisions and textcat's attribution. |

## The editor

EXP192's survey rates the editor the hardest part. CodeMirror's live preview hides markers but keeps them editable, through atomic ranges and inline widgets, and its undo works by edit transactions. The native editor therefore needs those three things from the start. It is a new kit component, `zui::kit::TextArea`, on the refactored zui's component folder layout, and is reviewed with RUS764.

**What it does:**
- **Text:** a `String` buffer with a line index, enough for notes up to 1 MiB, since zui uses only the standard library. Caret movement by character, word, line and page. Selection with Shift and the pointer, double and triple click, cut, copy, paste, soft wrap, scroll, and find (Ctrl+F).
- **Concealed ranges.** The owner marks source ranges as hidden, and the caret moves over them as one atomic unit, as CodeMirror's atomic ranges do. That is how markers stay hidden under the caret.
- **Inline widgets.** A concealed range can show a widget instead, such as a task checkbox, which reports clicks.
- **Transactions.** Every change is a transaction of edits. Undo and redo step whole transactions, with typing coalesced into one. A paste that renumbers a list, or a sidekick edit, is one undo step.

Notes supplies the Markdown from `aura-core-notes`:
- styling and concealment, with Ctrl+Shift+M toggling raw source;
- list continuation, paste renumbering and task toggles;
- Ctrl+B, Ctrl+I and Ctrl+U for bold, italic and underline.

Source mode ships first in phase 9, then live preview in the same phase.

**Saving** uses textcat's scheduler: 500 ms idle, at least every 2 s while typing, and on switching notes, leaving the app or quitting. There is a save indicator in the title bar.

**Drawing:** in the terminal, cells. On the desktop, native Geist Mono, with IME through the native chat input's path (`aura-desktop/src/shell/ime.rs`).

**Later, not v1:**
- the floating selection toolbar (a zui popup), in polish;
- textcat's tables grid (`tables.ts`, 1,112 lines), which needs editable cells inside a widget. Until then, tables show as aligned source.

Markdown in the sidekick's chat uses Aura's existing chat renderer, so no Markdown crate such as pulldown-cmark is added.

## The Notes list (left panel)

From top to bottom:
- **A search field** (zui `TextInput`). It matches file names, entity labels and note contents. `+` creates a note named after the query.
- **Recent,** folded: the 10 most recently edited notes.
- **Each root as a folder tree,** loaded lazily, at the shared list pitch. Folders remember whether they were open, as textcat's `expanded` does.
- **People, Topics and Agents,** from the index. A click opens the entity in Details.

Actions:
- new note (`+`, Ctrl+N, `/notes new`, with textcat's naming);
- new folder and rename;
- trash, with Undo in a notification;
- remove an empty folder, and add or remove a root;
- sync, stop syncing and remove from cloud, per root, once phase 7 is in;
- "Move to…" in the menu from the start, and drag to move in polish.

Keys follow the shell's conventions, and Alt+Shift+N brings Notes to the front.

## The sidekick: mapped onto Aura's agents and models

This is how textcat's sidekick maps onto Aura, with no Anthropic key of its own:

| textcat | Aura |
|---|---|
| Anthropic only, called from `textcat-ai` with your key | The sidekick is an Aura agent and calls models through Aura's gateway, on any provider. No key is asked for, and textcat's keychain entry is left alone. |
| A model per chat, with a default for new chats in Settings | The agent's own model picker, per chat. The Notes area of Settings holds the default for new chats, which starts as your Aura default. |
| `max_tokens` 4096 | The agent's output limit, from the same setting. |
| Chats belong to a note; opening a note reopens its last chat; a roster lists the others | **Each chat is one instance of the permanent `sidekick` agent,** tied to the note's path. Opening a note brings its latest instance on screen, the roster lists the others, and "New chat" starts another. These instances are left out of PROJECTS, as channel members are. Titles come from Aura's agent titling. |
| Renaming a note moves its chats; deleting a note deletes them | Rename and move update the instances' tie. Trashing a note archives them, which Aura can undo, rather than deleting them. |
| Cancel a streaming reply | Aura's stop. |
| The note goes in only when attached with one click: `<file>…</file>` in the system prompt, capped at 64 KiB | **Kept as a one-click attach,** with the same cap and the same note when the file was cut. Every message also carries the note's path, title and the selection, so `read_note` can fetch the rest when needed. |
| "Let AI edit this file," off by default and saved per file. When off, the tool isn't sent at all | **Kept.** The switch is saved per note, and `edit_note` is offered only while it is on. |
| `edit_file` with `str_replace`, `replace_all` and `append`, no path. Computed against the editor's current text and applied as one undoable change | **`edit_note`, the same three operations** with no path: the chat's note is the target. The session applies them to the note's live text, which the editor sends it as you type. The editor receives them as one transaction, keeps your caret and flashes the changed lines. A revision is taken first. If an anchor no longer matches, the tool says so to the agent, as textcat's does. |
| A preview while the model is still writing, outside undo and autosave | **Later,** in polish: a ghost layer on `TextArea`. v1 applies the edit when the tool call completes. |
| Refuses read-only, binary and files over 64 KiB; stops after 8 tool rounds | **Kept.** The 8-round limit goes in the sidekick's definition. If Aura's agent definitions have no such field yet, phase 6 adds one. |
| `@claude`, the one built-in agent, set up in the inspector; mentioning it opens a chat for that note | `@sidekick`, with `@claude` kept as an alias, opens the note's sidekick chat. `@name` for any other Aura agent links to that agent, and Details shows its card. Directives stay recorded and inert. |
| `chats.sqlite3` is the only copy of past chats | Imported once as read-only transcripts, shown in the note's roster as "from textcat". They aren't turned into live agents, since their tool calls and attachments can't be replayed. |

Edits from outside (textcat, another editor, an agent's file tools) arrive through the watcher. A clean three-way merge with your unsaved text applies by itself. A real conflict stops writes and asks, as textcat does.

**One chat on screen.** While Notes is in front, the sidekick is the agent on screen, and its chat is drawn in the right column. Leaving Notes gives Home's agent and chat tab back exactly as they were.

## Phases

Each phase is one branch through the merge queue, with its tests in `tests/it/`. Each passes fmt, clippy `-D warnings`, the file-size check, and `cargo hakari generate && cargo hakari manage-deps` when it changes dependencies, and writes a `changelog.d/` entry.

```mermaid
flowchart LR
  P1[1 core port] --> P2[2 files store] --> P3[3 Postgres copy]
  P2 --> P4[4 textcat import]
  P2 --> P5[5 session API] --> P6[6 tools + sidekick]
  P5 --> P7[7 sync]
  Z[zui refactor phases 1-3, RUS764] --> U1[8 kit TextArea]
  P5 --> U2[9a app shell + list]
  U1 --> U3[9b editor]
  U2 --> U3 --> U4[10 sidekick column]
  P6 --> U4 --> U5[11 polish]
```

**Not UI, can start now:**
1. **Core port.** `aura-core-notes` and `docs/notes.md`. Tests: textcat's mention fixtures, table-driven; naming; scanner and concealment ranges; editing commands; the three edit operations, including a missing or ambiguous anchor; the three-way merge; the autosave scheduler on a fixed clock; serde round-trips.
2. **Files store.** `aura-store-notes` without sync. Tests use `tempfile`: path traversal refused; an atomic write leaves the old file whole under a simulated failure; line endings kept; binary read-only; the lazy tree; rename, move, trash, restore and purge; the own-write filter; re-indexing only on a hash change; revisions pruned at 50; `note_entities` round-trips.
3. **Postgres copy** of codes 43 and 44, with the `docs/postgres-stores.md` rows and the live tests.
4. **textcat import.** `aura-store-notes-import`. Tests use fixture copies of textcat's settings file and both SQLite databases: roots and editor settings are read; entity metadata lands in `note_entities`; chats become transcripts; textcat's files are never written.
5. **Session API.** Requests, updates, live text, the watcher, merge and conflict, and the 30-day purge, with a first-run offer to open your textcat roots and import. Tests drive the event loop as `event_loop/tests/release_feed.rs` does.
6. **Tools and the sidekick.** `NoteKeeper`, `read_note`, `search_notes`, `edit_note`, the hub route, `sidekick.md`, chat instances tied to a note, and the per-note switch. Tests: `edit_note` isn't offered while the switch is off; it refuses read-only, binary and files over 64 KiB; the round limit holds; a mock-model agent edits a note end to end and the UI gets one transaction.
7. **Sync.** The ported `textcat-sync` with zOS sign-in. Tests: `reconcile::decide` over textcat's three-state cases; conflict copies; remote deletions go to the trash; the client against a local fake of the cloud API.

**UI, after RUS764's zui phases land.** The refactor has three phases. Phase 1 makes zui one crate with `zui::kit` (PR #909). Phase 2 adds `Keyed`, `Cx::forward` and slots. Phase 3 puts every component on the folder layout. Notes UI starts when phase 3 is on main, so it is written once against the final shape. I asked RUS764 to confirm this split and have no reply yet.

8. **Kit `TextArea`.** Tests: editing over multi-byte text; the caret across concealed ranges and widgets; transactions and undo coalescing; wrap; scroll-into-view; its classes and states.
9. **9a App shell and list.** `ShellApp::Notes` right of Home, the Carbon `notebook` icon, Alt+Shift+N and `/notes`, and the full left panel with a read-only center. **9b The editor:** source mode, then live preview, the editing commands, autosave and its indicator, the conflict prompt, and desktop IME. Tests: shell switching and memory, list actions, keys through to a saved file, the conflict path, cell and pixel goldens in both modes, and the IME checklist steps.
10. **Sidekick column.** CHAT with the roster, one-click attach and the edit switch; DETAILS with the inspector, backlinks, note info and revisions; and live edits. Tests: Home's agent comes back on leaving; an edit lands beside unsaved text as one undo step; a conflicting edit loses nothing; reopening a note brings back its last chat.
11. **Polish.** Selection toolbar, drag to move, the streaming edit preview, "Send to channel…", help and shortcuts, and a performance check: typing in a 1 MiB note within `docs/performance.md`'s frame budget.

**Later, not v1:** the tables grid, PDF and DOCX export, and moving textcat's cloud into the monorepo.

## Risks

- **The native editor.** Concealment, widgets and transactions are new to zui. Mitigation: they are designed into `TextArea` from the start, source mode ships before live preview, and tables wait.
- **Two editors on the same files during the switch.** textcat and Aura may both have a note open. Both write atomically, both watch, and both stop and ask on a conflict. Aura's own-write filter ignores textcat's temp files.
- **textcat's cloud is a dependency.** If it changes or goes away, sync stops, but the notes stay whole on disk. D12 decides its long-term home.
- **SQLite's C build** is held to the import crate. If you'd rather not carry it, the import can be dropped. The cost: entity fields and past chats stay in textcat.
- **Large note folders.** Phase 2 measures a 10,000-note scan; a disk cache for the index is added only if it is slow.
- **Waiting on zui.** If phase 3 slips, phases 1 to 7 still land. Don't build Notes UI on the old API.
- **The single chat panel** moves to the right column while Notes is in front. The desktop's chat painter assumes the center column's width; phase 10's pixel goldens cover it.
- **Privacy.** Bodies are never logged; tools log paths and sizes. A note reaches a model only when attached or read with `read_note`.

## Decisions

Each is my recommendation; change any in review.

- **D1 Source of truth:** `.md` files on disk, as in textcat. Aura's stores keep only entity fields, revisions and imported chats.
- **D2 Reuse:** port textcat's crates into Aura crates, rather than a path dependency or vendoring.
- **D3 Format:** plain Markdown with no frontmatter, plus textcat's tags, mentions, links and inert directives.
- **D4 Editor:** live preview as in textcat, built on a kit `TextArea` with concealed ranges, widgets and transactions. Source mode ships first.
- **D5 List:** textcat's folder trees, plus Recent and content search.
- **D6 Sidekick:** each chat is an instance of the `sidekick` agent tied to its note, on Aura's models through the gateway. No Anthropic key.
- **D7 Context and edits:** one-click attach capped at 64 KiB, and `edit_note` only while the per-note switch is on, applied as one undo step after a revision.
- **D8 Sync:** port `textcat-sync` and keep textcat's cloud, opt-in per root, rather than build sync on Aura's Postgres.
- **D9 Import:** read textcat's roots, settings, entity fields and chats once, in a crate of their own. textcat's files are never written.
- **D10 Export:** not in v1. PDF and DOCX come later.
- **D11 Placement:** Notes in the dock right of Home (Home, Notes, Profile, Dev, Settings), Carbon `notebook` icon, Alt+Shift+N.
- **D12 textcat's cloud** stays deployed as it is. Moving it into the monorepo or onto Aura's Postgres is a later decision.
- **D13 Trash:** an Aura-owned trash folder with a 30-day purge. A trashed note's sidekick chats are archived, not deleted.
