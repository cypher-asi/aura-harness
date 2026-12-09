---
name: 'Notes: rebuild textcat as Aura''s native notes app'
overview: 'Add a Notes app to the dock, right of Home: the left panel lists every note (folders, search, create, rename, move, delete), the center panel is a Markdown editor, and the right column is the sidekick, an Aura agent that reads and edits notes with you. The note model, storage, sync and sidekick tools land first; the UI follows once RUS764''s zui refactor phases land, built as zui components.'
created_at: 2026-12-09T06:16:12Z
author: ea661ef22d44c453a74d1f93f95bc72569d0e98c005c66b836c257971e4f6786
model: claude/claude-opus-5-5
machine: aura-rus765-ea66
todos:
- id: p0-textcat-review
  content: Get textcat access from the user, compare its features, format and sidekick with this plan, and update the kept/changed/dropped table and importer
  status: pending
  phase: 'Phase 0: textcat'
- id: p1-core
  content: Create crates/core/aura-core-notes (ids, Note, NoteMeta, Folder, versions, title, Markdown scanner, outline, search, text-anchored edits) and docs/notes.md, with tests
  status: pending
  phase: Core (can start now)
- id: p2-store
  content: 'NoteStore in aura-store-db: sealed notes CF, n/ b/ r/ f/ keys, base_version checks, revisions pruned at 50, trash/restore/purge, atomic batches, tests'
  status: pending
  phase: Core (can start now)
- id: p3-shadow
  content: 'Postgres shadow store for notes: aura-db codes, aura-store-shadow module, postgres-stores.md rows, live tests'
  status: pending
  phase: Core (can start now)
- id: p4-session-api
  content: NotesRequest/NotesUpdate in aura-ui events and aura-app event_loop/notes handlers, search, 30-day purge, event-loop tests
  status: pending
  phase: Core (can start now)
- id: p5-tools-sidekick
  content: Note tools over NoteKeeper in aura-exec-tools, host keeper in aura-app, hub-tool route for cloud agents, sidekick.md definition, tests incl. mock-model edit end to end
  status: pending
  phase: Core (can start now)
- id: p6-import-export
  content: aura notes import/export of Markdown folders in aura-cli, with round-trip tests
  status: pending
  phase: Core (can start now)
- id: u1-text-area
  content: 'After zui refactor phase 3: zui::kit::TextArea (buffer, caret, selection, undo, wrap, scroll, find) in repos/zui on the component folder layout, with tests; reviewed with RUS764'
  status: pending
  phase: UI (after zui phases 1-3)
- id: u2-shell-list
  content: ShellApp::Notes right of Home (notebook icon, Alt+Shift+N, /notes), left list with search, folders, create/rename/move/pin/delete, read-only center, goldens
  status: pending
  phase: UI (after zui phases 1-3)
- id: u3-editor
  content: 'Host TextArea in the center: Markdown styling and behaviors, autosave, SaveRejected handling, desktop painting and IME, tests and goldens'
  status: pending
  phase: UI (after zui phases 1-3)
- id: u4-sidekick
  content: 'Right column CHAT/OUTLINE/INFO: sidekick as agent on screen in Notes, Home agent restored on leave, note context per message, live agent edits with rebase, flash, undo and conflict bar, revisions restore, tests'
  status: pending
  phase: UI (after zui phases 1-3)
- id: u5-polish
  content: Send to channel, drag to move, help and shortcuts, docs/notes.md completed, 1 MiB typing performance check
  status: pending
  phase: UI (after zui phases 1-3)
---

# Notes: rebuild textcat as Aura's native notes app

Add a Notes app to the dock, right of Home: the left panel lists every note (folders, search, create, rename, move, delete), the center panel is a Markdown editor, and the right column is the sidekick, an Aura agent that reads and edits notes with you. The note model, storage, sync and sidekick tools land first; the UI follows once RUS764's zui refactor phases land, built as zui components.

## Todos

- [ ] Get textcat access from the user, compare its features, format and sidekick with this plan, and update the kept/changed/dropped table and importer
- [ ] Create crates/core/aura-core-notes (ids, Note, NoteMeta, Folder, versions, title, Markdown scanner, outline, search, text-anchored edits) and docs/notes.md, with tests
- [ ] NoteStore in aura-store-db: sealed notes CF, n/ b/ r/ f/ keys, base_version checks, revisions pruned at 50, trash/restore/purge, atomic batches, tests
- [ ] Postgres shadow store for notes: aura-db codes, aura-store-shadow module, postgres-stores.md rows, live tests
- [ ] NotesRequest/NotesUpdate in aura-ui events and aura-app event_loop/notes handlers, search, 30-day purge, event-loop tests
- [ ] Note tools over NoteKeeper in aura-exec-tools, host keeper in aura-app, hub-tool route for cloud agents, sidekick.md definition, tests incl. mock-model edit end to end
- [ ] aura notes import/export of Markdown folders in aura-cli, with round-trip tests
- [ ] After zui refactor phase 3: zui::kit::TextArea (buffer, caret, selection, undo, wrap, scroll, find) in repos/zui on the component folder layout, with tests; reviewed with RUS764
- [ ] ShellApp::Notes right of Home (notebook icon, Alt+Shift+N, /notes), left list with search, folders, create/rename/move/pin/delete, read-only center, goldens
- [ ] Host TextArea in the center: Markdown styling and behaviors, autosave, SaveRejected handling, desktop painting and IME, tests and goldens
- [ ] Right column CHAT/OUTLINE/INFO: sidekick as agent on screen in Notes, Home agent restored on leave, note context per message, live agent edits with rebase, flash, undo and conflict bar, revisions restore, tests
- [ ] Send to channel, drag to move, help and shortcuts, docs/notes.md completed, 1 MiB typing performance check

<!-- end of generated header: edit below -->

## Read this first: textcat was not reachable

I could not find textcat from where I run:
- `../textcat` doesn't exist on this cloud machine. Only this repo is cloned here.
- `cypher-asi/textcat` returns 404 to the bot account, and no other repo under `cypher-asi` mentions it. The only trace in this repo is a test string, `rm -rf ... textcat/target`, which shows it is a Rust project.

So this plan is built from three sources:
- what you described;
- how Aura already builds apps, stores and agent tools;
- the Notes app in `cypher-asi/aura-os` (`interface/src/apps/notes`, `crates/aura-os-storage/src/types/note.rs`), the closest notes app in the org. It may well share textcat's design. It has Markdown notes, nested folders, a tree list, and a sidekick with Outline, Info and Comments tabs.

**What I need from textcat before the UI phases start (phase 0):**
- read access to the repo, or a copy of it on this machine;
- its note format and where it stores notes (files, SQLite, something else), so the importer reads them;
- its editor behavior: Markdown source or WYSIWYG, key bindings, slash commands, task lists, tables, links between notes, images;
- whether it has folders, tags, pins or links between notes;
- what its sidekick does, and which model or API it calls.

The core phases (1 to 6) don't depend on these answers. Phase 0 is a short gap review once textcat is readable: it updates this plan's "kept, changed, dropped" table before UI work starts.

## The core of textcat as this plan assumes it

| Area | Assumed core | In Aura's Notes |
|---|---|---|
| Notes | Markdown text with a title | **Kept.** The title is the first `# heading` or the first line; it can be renamed explicitly. |
| Folders | Nested folders | **Kept.** Nested folders, shown as folds in the list. |
| List | Every note, newest first, with search | **Kept.** Pinned notes first, then by last edit; search covers titles and bodies. |
| Editor | Markdown editing with live styling | **Kept, rebuilt** as a zui component: the source stays Markdown, styled as you type. |
| Sidekick | AI help beside the note | **Changed.** The sidekick is an Aura agent with note tools, plus Outline and Info tabs. |
| Storage | Local files or a database | **Changed.** Stored in Aura's sealed store, copied to Postgres like every store, with Markdown import and export. |
| Comments, publishing, blog fields (aura-os) | Multi-user features | **Dropped** for v1. Notes are single-user. |

## Where Notes lives in the repo

Notes follows the layout workflows and the release feed already use (`docs/workflows.md`, "Crates and layout"). There is one new crate, and the rest are modules in existing crates:

| Piece | Where | What it holds |
|---|---|---|
| Domain | **new** `crates/core/aura-core-notes` | `NoteId` and `FolderId` (UUID v4 newtypes, validated at the boundary), `Note`, `NoteMeta`, `Folder`, `NoteVersion`, `NoteTree`, title derivation, a line-based Markdown scanner (headings, lists, tasks, fences, quotes, inline marks) for styling and the outline, search matching, and text-anchored edits (`TextEdit { old, new }`) and how to apply them. Pure, `serde`, no IO and no tokio. |
| Store | `aura-store-db/src/notes/` | `NoteStore` over a new sealed column family, `notes`. |
| Postgres copy | `aura-store-shadow/src/domains/stores/notes.rs` | The shadow store, following `docs/postgres-stores.md`. |
| UI API | `aura-ui/src/events/views/notes.rs` | The `NotesRequest` and `NotesUpdate` enums: one nested variant each in `UiEvent` and `UiCommand`, since `event.rs` and `command.rs` are at the line limit. |
| Session | `aura-app/src/event_loop/notes/` | Serves the requests, runs search, holds the `NoteKeeper` the tools use, and pushes live changes to the UI. |
| Agent tools | `aura-exec-tools/src/notes/` | `list_notes`, `search_notes`, `read_note`, `create_note` and `edit_note`, over a `NoteKeeper` trait that the host implements. This is the same pattern as `MemoryKeeper` in `memory.rs`, so the tools crate needs no store. |
| Sidekick agent | `aura-engine-registry/src/definitions/sidekick.md` | A built-in permanent agent with the note tools. |
| UI components | `repos/zui/src/kit/text_area/` (new kit component); `aura-ui-widgets/src/components/notes/` | The multi-line editor goes in the kit. The list rows, outline and info views go in the widgets crate. |
| UI state and drawing | `aura-ui-terminal/src/app/notes/`, `renderer/notes/`; `aura-desktop` for native text painting and IME | `ShellApp::Notes`, the three panels, keys and the pointer. |
| CLI | `aura-cli` | `aura notes import <dir>` and `aura notes export <dir>`. |
| Docs | `docs/notes.md` | The design: model, storage keys, API and decisions. |

I'm not adding a new UI crate. The release feed already shows the pattern: zui components live in `aura-ui-widgets`, and the app's state lives in `aura-ui-terminal`.

## Storage, and how it fits Aura's storage and sync

Notes uses one sealed column family, `notes`, in the hub's agent-state RocksDB. It is added to `EXPECTED_COLUMN_FAMILIES`, `ALL_CFS` and `SEALED_VALUE_CFS`:

| Key | Value |
|---|---|
| `n/{note_id}` | `NoteMeta`: title, folder, pinned, created, updated, version, word count, `trashed_at` |
| `b/{note_id}` | The Markdown body, at most 1 MiB |
| `r/{note_id}/{version:010}` | A revision snapshot of the body |
| `f/{folder_id}` | `Folder`: name, parent, created |

How changes are written:
- **Atomic writes.** Every change is one `WriteBatch`, so the meta, the body and any revision land together or not at all.
- **Versions.** A save carries `base_version`. A stale save is refused with the stored version, the same way workflows refuse a stale `SaveGraph`.
- **Revisions.** A snapshot is taken before every agent edit, before a restore, and at most once every 10 minutes of typing. The newest 50 per note are kept; older ones are pruned in the batch that adds a new one.
- **Delete.** A deleted note goes to "Recently deleted" (`trashed_at` is set). The session purges it after 30 days. Restore and "Delete now" are offered there.

How notes sync:
- **The hub is the source of truth.** The local app is the hub, as it is for every store. Cloud agents never hold notes. Their note tools reach the hub through the existing hub tools (the `HubTool` path in `aura-node`).
- **Postgres** copies notes the way every Phase 5 store is copied (`docs/postgres-migration.md`). The store takes the next free `keyed_rows` codes in `aura-db/src/codes.rs` (43 to 45 today) for `notes`, `note_bodies` and `note_revisions`. It is copied and verified in shadow mode. Reads from the copy come with read mode, and editing on another device comes with primary mode, as for every other store. Notes adds no sync engine of its own.
- **Import and export.** `aura notes import <dir>` reads a folder of `.md` files: subfolders become folders and file times become created and updated. This is how your textcat notes come in; a reader for textcat's own format is added in phase 0 if it isn't Markdown files. `export` writes the same layout back.

## The editor

The editor is a new zui kit component, `zui::kit::TextArea`, in `repos/zui/src/kit/text_area/`. It follows the folder layout in §4 of the refactored design: `mod.rs` for the logic, `view.rs`, `style.rs`, `tests.rs`, plus concern files such as `buffer.rs`, `wrap.rs` and `undo.rs`. zui stays standard-library only, so the buffer is a `String` with a line index, which is enough for bodies up to 1 MiB.

What it does:
- typing, caret movement by character, word, line and page, and selection with Shift and the pointer;
- double and triple click, cut, copy and paste;
- coalesced undo and redo, soft wrap and scroll (zui's `Scroll`);
- find in the note with Ctrl+F.

Styling comes from props: the owner passes styled spans for each line. Notes builds those spans with `aura-core-notes`'s scanner:
- headings are bold and use the accent color;
- list markers, quotes and fence lines are muted;
- inline code and code fences use the code face;
- `**bold**` and `*italic*` show their marks dimmed.

Markdown behaviors live in Notes, outside the kit component:
- Enter continues a list or task item, and ends it on an empty item.
- Tab and Shift+Tab indent and outdent list items.
- A click on `[ ]` toggles a task.
- Ctrl+B, Ctrl+I and Ctrl+K wrap bold, italic and a link.

Saving and drawing:
- **Autosave.** The note saves 1 second after the last keystroke, and also when you switch notes, leave the app or quit. A dot in the title bar shows unsaved changes.
- **Terminal.** The text is drawn in cells through `zui_look`.
- **Desktop.** The text is drawn natively through `zui_paint` in Geist Mono, as the grid is. Input methods (IME) go through the path the native chat input already uses (`aura-desktop/src/shell/ime.rs`).

## The Notes list (left panel)

The left panel shows, from top to bottom:
- **A search field.** It uses zui's `TextInput`, like the app's other list searches. Filtering is live: case-insensitive, and every word must match the title or the body. A match shows a one-line snippet under its title.
- **Pinned notes,** then **folders,** shown as folds with their notes inside, then **loose notes,** newest edit first. At the end, **Recently deleted**, folded.
- **Each row** shows the title and a relative time (`2h`), using the shared list row pitch.

Actions:
- **Create.** The `+` in the panel header, Ctrl+N, or `/notes new` makes a note in the open folder and puts the caret in the editor. The folder menu offers "New folder".
- **Rename.** For a folder: double click, or "Rename" in the menu. For a note, renaming sets its explicit title.
- **Move.** "Move to…" in the menu. Drag and drop comes later.
- **Pin and unpin.**
- **Delete.** It goes to Recently deleted, with a notification that offers Undo. A folder can only be deleted when it is empty; this is the safe default.
- **Keys** follow the shell's conventions: Up and Down (or `j` and `k`) pick a note, Enter or Right moves into the editor, Esc goes back to the list, and Alt+Shift+N brings Notes to the front from anywhere.

## The sidekick (right column)

The right column has three tabs, using the existing `Tabs` component:
- **CHAT** is the default. It is your chat with the `sidekick` agent.
- **OUTLINE** lists the note's headings. A click jumps the editor to the heading.
- **INFO** shows created and updated times, words, reading time, the folder and the revision history. A revision can be previewed and restored.

How the chat ties to Aura's agents:
- **One agent, kept running.** `sidekick` is a built-in permanent agent (`definitions/sidekick.md`), started once per user on first use and kept. It is a real agent, so it has the user's model choice, placement, memory, approvals, record and cost footer like any other.
- **It sees the open note.** Each message you send from the sidekick carries a short context block: the open note's id, title, version, the caret's heading and any selected text. The agent reads more through `read_note`, `search_notes` and `list_notes`.
- **It edits through `edit_note`.** The tool takes `{ id, base_version, edits: [{ old_text, new_text }] }`, anchored on text the way `edit_file` is, so it still applies while you keep typing elsewhere in the note. The session snapshots a revision, applies the edit, bumps the version and sends `NotesUpdate::Changed` with the edits.
- **The editor rebases live.** It applies those same edits to its buffer, keeps your caret, and flashes the changed lines. The agent's edit is one undo step. If an edit's `old_text` no longer matches your unsaved text, a bar offers "Keep mine" or "Take sidekick's" and nothing is lost: the revision holds the version from before the edit.
- **It can hand work on.** It can send the note, or a selection, to a channel as a message or a task, through the existing channel tools. "Send to channel…" is also in the note's menu.
- **One chat on screen.** The app shows one chat at a time. While Notes is in front, the sidekick is the agent on screen and its chat panel is drawn in the right column. Leaving Notes puts Home's agent back on screen exactly as it was, kept the way `AppMemory` keeps each tab's agent.

## Phases

Each phase is one branch through the merge queue, with its tests in `tests/it/`. Each passes fmt, clippy with `-D warnings`, the file-size check (500-line files, 50-line functions) and `cargo hakari generate && cargo hakari manage-deps` when it changes dependencies. Each writes a `changelog.d/` entry in its project.

```mermaid
flowchart LR
  P0[0 textcat gap review] -.-> U1
  P1[1 core model] --> P2[2 store] --> P3[3 Postgres copy]
  P2 --> P4[4 session API] --> P5[5 tools + sidekick agent]
  P2 --> P6[6 import/export CLI]
  Z[zui refactor phases 1-3, RUS764] --> U1[7 kit TextArea]
  P4 --> U2[8 Notes app shell + list]
  U1 --> U3[9 editor in the center]
  U2 --> U3 --> U4[10 sidekick column]
  P5 --> U4 --> U5[11 polish + docs]
```

**Not UI, can start now:**
1. **Core model.** Create `aura-core-notes` and `docs/notes.md`. Tests: serde round-trips of every persisted type, id validation, title derivation, outline extraction, search matching (table-driven), and text-anchored edits (applied, ambiguous match refused, missing match refused).
2. **Store.** `NoteStore` in `aura-store-db`. Tests: create, save and read; a stale `base_version` is refused; meta, body and revision land together in one batch, and nothing lands when a write fails partway; revisions are pruned at 50; trash, restore and purge; the column family is sealed; folder moves; a 1 MiB body is accepted and a larger one refused.
3. **Postgres copy.** The shadow store and its codes in `aura-db`, the rows in `docs/postgres-stores.md`, and the live tests in `tests/it/stores/notes.rs`.
4. **Session API.** `NotesRequest` (`Tree`, `Open`, `Create`, `Save`, `Rename`, `Move`, `Pin`, `Delete`, `Restore`, `Purge`, `Search`, `Revisions`, `RestoreRevision`, `CreateFolder`, `RenameFolder`, `DeleteFolder`) and `NotesUpdate` (`SetTree`, `SetNote`, `Saved`, `SaveRejected`, `Changed`, `SearchResults`, `SetRevisions`, `ActionFailed`). Then the handlers in `aura-app`, and the 30-day purge on the session's timer. Tests drive the event loop as `event_loop/tests/release_feed.rs` does.
5. **Tools and the sidekick agent.** The note tools and `NoteKeeper`, the host's keeper in `aura-app`, the hub-tool route for cloud agents, and `definitions/sidekick.md`. Tests: each tool against a fake keeper; a stale `edit_note` is refused; the tools refuse a trashed note; a cloud call goes through the hub; an end-to-end test where a mock-model agent edits a note and the UI gets `Changed`.
6. **Import and export CLI.** Tests: a temp folder of `.md` files round-trips through import and export with its folders and times.

**UI, after RUS764's zui phases land:**

The current zui refactor (design §8) has three phases. Phase 1 makes zui one crate with the kit in `zui::kit` (PR #909, in the queue now). Phase 2 adds the component model: `Keyed`, `Cx::forward` and slots. Phase 3 puts every component on the folder layout, with class constants and slotted `Panel` and `Collapsible`. Notes UI work starts once phase 3 is on main, so it is written once against the final shape.

7. **Kit `TextArea`** in `repos/zui`. It is a standard component, so it is reviewed with RUS764. Tests: editing, caret and selection over multi-byte text, undo coalescing, wrap with `MonoMeasure`, scroll-into-view, and its view's classes and states.
8. **Notes app shell and list.** `ShellApp::Notes` goes in the dock right of Home, with a Carbon `notebook` icon added to `aura_ui::icon`, Alt+Shift+N and `/notes`. The left list is fully wired. The center shows the open note read-only through the existing Markdown renderer, and the right column is empty. Tests: shell switching and memory, every list action through the session API, search, and the cell and pixel goldens for the three panels.
9. **Editor in the center.** `TextArea` hosted in the center panel, Markdown styling and behaviors, autosave, `SaveRejected` handling, and desktop painting and IME. Tests: key-driven editing to a saved body, autosave timing on a fixed clock, list continuation and task toggles, goldens, and the IME checklist steps for the editor.
10. **Sidekick column.** The CHAT, OUTLINE and INFO tabs; the sidekick as the agent on screen while Notes is in front, with Home's agent given back on leaving; the note context sent with each message; and live agent edits with rebase, flash, one undo step and the conflict bar. Tests: leaving Notes restores Home's agent and chat tab; an agent edit lands in an open editor with unsaved text elsewhere; a conflicting edit shows the bar and loses nothing; clicking an outline row jumps to its heading; restoring a revision.
11. **Polish.** "Send to channel…", drag to move, the help text and shortcuts list, the rest of `docs/notes.md`, and a performance check: typing in a 1 MiB note keeps the frame budget in `docs/performance.md`.

## Risks

- **textcat's real feature set is unknown.** Phase 0 closes this. Until then, phases 1 to 6 only build what any notes app needs, and the import covers Markdown folders.
- **Waiting on zui.** If phase 3 slips, phases 1 to 6 still land. My recommendation: don't build Notes UI on the old `zui-kit` API, because it would be rewritten within days.
- **The multi-line editor is the biggest new piece.** That covers wrapping, IME and large notes. My recommendation: a monospace grid, a 1 MiB cap, a wrap cache per line, and the chat input's proven IME path. Wrapping proportional text is a later option.
- **The single chat panel.** The app assumes one agent on screen, and the desktop's native chat painter is laid out for the center column. My recommendation: move the one chat into the right column while Notes is in front, rather than run two chats at once. The risk is in the painter's width assumptions, which phase 10's pixel goldens cover.
- **You and the sidekick editing at once.** Text-anchored edits, the rebase, revisions and the conflict bar cover it, and phases 5 and 10 test both paths.
- **Privacy.** Bodies are sealed at rest and never logged, and tools log ids and sizes only. Only the sidekick has note tools by default.

## Decisions

Each is my recommendation and can be changed in review:

- **D1 Storage:** a sealed RocksDB column family with the Postgres copy, rather than loose Markdown files. It is consistent with every other Aura store, encrypted at rest and versioned. Markdown import and export keep the files portable.
- **D2 Format:** Markdown (CommonMark with GFM task lists and tables) as the stored and edited text.
- **D3 Editor:** Markdown source with live styling, not WYSIWYG. It works the same in the terminal and on the desktop, and what you type is what is stored.
- **D4 Scope:** notes are user-wide, not tied to a project or channel, with nested folders. A link to a project or channel can come later.
- **D5 Sidekick:** one kept `sidekick` agent per user, rather than an agent per note. This keeps the agent lists clean and keeps the sidekick's memory. Each message carries the open note's context.
- **D6 Agent edits** apply directly, as one undo step, with a revision taken first. They are not proposals waiting for your accept.
- **D7 Delete** goes to Recently deleted for 30 days. A folder must be empty to be deleted.
- **D8 Placement:** Notes sits in the dock right of Home, so the dock reads Home, Notes, Profile, Dev, Settings. It uses the Carbon `notebook` icon and Alt+Shift+N. I read your "Notes folder to the right of home" as this dock app.
- **D9 Dropped for v1:** comments, publishing and blog fields (from aura-os), sharing, and vim keys in the editor.
- **D10 Other agents** get no note tools unless their definition lists them.
- **D11 Your textcat notes** come in through `aura notes import`, plus a textcat-format reader in phase 0 if they aren't Markdown files.
