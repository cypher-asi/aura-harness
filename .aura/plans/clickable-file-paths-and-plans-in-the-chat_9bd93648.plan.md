---
name: Clickable file paths and plans in the chat
overview: Make file paths that agents write in chat prose into links that open the file over the chat, the way a read_file step does, with plan files opening as plan documents. Also make a create_plan step open its plan for cloud agents, where it now opens the raw output.
created_at: 2026-12-05T04:36:24Z
author: d518590ee11e70a5d6b3f0d6ee2e03b9df290227f0d53fd377eefbcffbd7aa68
model: claude/claude-opus-5-5
machine: aura-rus447-d518
todos:
- id: start
  content: git_start_task; tell RUS443 about inline.rs, chat_links.rs and host_chat.rs edits
  status: pending
- id: file-path
  content: identifiers::file_path (file-like paths, optional :line) with table tests
  status: pending
- id: file-links
  content: 'app/file_links.rs: aura-file: scheme, target parsing, open_file_link with sandbox containment and line jump (local and remote)'
  status: pending
- id: inline-links
  content: 'inline.rs: link code spans and identifier ranges that are file paths; new_link accepts aura-file:'
  status: pending
- id: dispatch
  content: Dispatch file links in open_link_at, open_chat_link; copy_link_at copies the path
  status: pending
- id: plan-step
  content: 'open_tool_step: create_plan step opens its plan for cloud agents and from the call'
  status: pending
- id: tests
  content: 'Tests: inline links, open_file_link local/remote/refused, click paths, create_plan step'
  status: pending
- id: verify
  content: fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Clickable file paths and plans in the chat

Make file paths that agents write in chat prose into links that open the file over the chat, the way a read_file step does, with plan files opening as plan documents. Also make a create_plan step open its plan for cloud agents, where it now opens the raw output.

## Todos

- [ ] git_start_task; tell RUS443 about inline.rs, chat_links.rs and host_chat.rs edits
- [ ] identifiers::file_path (file-like paths, optional :line) with table tests
- [ ] app/file_links.rs: aura-file: scheme, target parsing, open_file_link with sandbox containment and line jump (local and remote)
- [ ] inline.rs: link code spans and identifier ranges that are file paths; new_link accepts aura-file:
- [ ] Dispatch file links in open_link_at, open_chat_link; copy_link_at copies the path
- [ ] open_tool_step: create_plan step opens its plan for cloud agents and from the call
- [ ] Tests: inline links, open_file_link local/remote/refused, click paths, create_plan step
- [ ] fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; fix fallout
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## What works today and what doesn't

The chat already opens files and plans from a few places. Clicking a `read_file` step opens the file in the file view (`app/tool_view.rs`). Clicking a plan card opens the plan dialog (`app/plan_card.rs`, `ChatAction::OpenPlan`). `App::open_file` and `App::open_plan_doc` read the file locally, or ask the cloud machine for it (`app/remote_files.rs`).

Two things are missing:

- **Paths in prose are not links.** When an agent writes `repos/aura-harness/changelog.d/x.md` or `.aura/plans/foo.plan.md` in a reply, the inline parser (`renderer/markdown/inline.rs`) styles it as terminal text, through `identifier_ranges` or as inline code, but gives it no link. The only links are web and mail addresses (`is_openable_url`) and agent codes (`aura-agent:<id>`, `app/agent_links`).
- **A `create_plan` step on a cloud agent opens the wrong thing.** `plan_file` in `tool_view.rs` only accepts a plan saved on this computer. On a cloud machine it returns `None`, so the step's long output opens as a log instead of as the plan.

Both front ends build chat prose with the same `parse_linked`: the terminal through `Rendered::wrap` and the desktop through `markdown/doc.rs`. Both hand a clicked link to the app, through `App::open_link_at` and `App::open_chat_link`. Adding the link in the parser and the dispatch in the app therefore covers the terminal and the desktop app at once, and a long path that wraps stays one link.

## File links

Add a new module `app/file_links.rs`, kept under 500 lines with its tests in `app/file_links/tests.rs` if needed. It holds:

- `FILE_LINK_SCHEME = "aura-file:"` and `file_link_url(path, line)`. This scheme is never handed to the system's opener.
- `file_link_target(url) -> Option<FileTarget { path, line }>`. It parses `aura-file:<path>` with an optional `:<line>`.
- `App::open_file_link(target)`, which opens the target:
  - **Resolve.** A relative path is joined to `self.sandbox.root()`, the workspace of the agent on screen. An absolute path is taken as given. With no root, it shows a warning notice.
  - **Contain.** On this computer, the path is canonicalized and must start with the canonical root and be a file. On a cloud machine, `..` segments are folded lexically and must not leave the root. Anything else gets a warning notice ("No file `x` in this agent's workspace"), and nothing opens.
  - **Open.** A `.plan.md` file (`is_plan_file`) goes through `open_plan_doc`. Any other file goes through `open_file`, with an optional line passed to `FileView::jump_to`. For a remote read, `PendingFile` gets an optional `line`, which `show_sandbox_file` applies once the text comes back.

In the parser, add `pub(crate) fn file_path(token) -> Option<(&str, Option<usize>)>` to `renderer/markdown/identifiers.rs`. It reuses `is_path` and accepts only paths that name a file: the last segment has an extension, or is a known file name or a dotfile. It also takes a trailing `:<line>` (and `:<line>:<col>`). Directories, branch names like `aura/foo-rus447`, `and/or` and URLs stay plain.

In `Inline` (`inline.rs`), when parsing prose (`identifiers` is true, so table cells stay as written):
- An inline code span whose whole text is a `file_path` is pushed inside a new link to `file_link_url`.
- An identifier range in literal text that is a `file_path` gets the same treatment.

`new_link` accepts `aura-file:` URLs next to openable web URLs. The text keeps its terminal-text style. The chat already underlines the link under the pointer, and that shows it can be clicked.

Dispatch goes in `open_link_at` (`app/chat_links.rs`) and `open_chat_link` (`app/host_chat.rs`). Each checks `agent_link_id`, then `file_link_target`, before `open_link`. `copy_link_at` copies a file link's path, not the `aura-file:` URL. `ChatAction::OpenLink`'s doc says file links open the file.

## Plans from steps

In `App::open_tool_step` (`tool_view.rs`), a `create_plan` step (`PlanCard::of(step)` is some) always opens its plan:
- a plan saved locally goes through `open_plan_doc` with the local file, as it does now;
- on a cloud machine, the path after `Plan saved: ` goes through `open_plan_doc`, which reads it remotely;
- otherwise it opens `DetailView::Plan(PlanDoc::from_call(&step.args))`.

Plan cards are unchanged; they already open from the call for cloud agents.

## Tests

- `identifiers` tests, table-driven, for `file_path`. `a.rs`, `src/a.rs:42`, `.aura/plans/x.plan.md`, `Cargo.toml` and `./x/y.md` are files. `aura/branch-rus1`, `and/or`, `crates/ui/`, `v1.2.3`, `https://x.dev/a.rs` and `Node.js` are not. A line number is read when there is one.
- `inline` tests: ``see `repos/x/a.rs` and src/b.rs:7`` gives two `aura-file:` links; a table cell (`parse_cell`) gives none; a path inside a markdown link keeps the link's URL.
- `file_links` tests with a `tempfile` workspace:
  - a file opens in the file view at its line;
  - a `.plan.md` opens as a plan document;
  - `../outside.rs`, a symlink out of the root and a missing file each give a notice and open nothing;
  - on a remote sandbox, `ReadSandboxFile` is sent, and the line is applied when the text comes back.
- A test for a click through `open_link_at` on a laid-out reply, and one through `chat_action(OpenLink)` on a hosted block, each opening the file.
- A `tool_view` test: a `create_plan` step with a remote sandbox opens the plan through a remote read, and with no sandbox root opens `DetailView::Plan` from the call.
- I'll run the existing markdown, chat link, agent code and desktop native chat tests and fix any fallout. One likely case is an agent code test that expects a path to stay unlinked.

## Coordination and shipping

RUS443 works on chat scrolling and the input. Before editing, I'll message them that this change touches `renderer/markdown/inline.rs`, `app/chat_links.rs` and `app/host_chat.rs`. I'll start a fresh branch with `git_start_task`. From `repos/aura-harness` I'll run `cargo fmt`, then `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and the file-size check. I'll add `repos/aura-harness/changelog.d/<branch>.md` (Added and Fixed), then `git_ship`.

## Decisions

- A path is a link by its shape. The parser checks no files while it draws, so nothing blocks the frame and it works for cloud machines. A click on a path that doesn't exist shows a notice.
- Paths resolve against the workspace of the agent on screen, and nothing outside it opens. This matches the rule for `plan_file` today.
- Only file-like paths become links. Directories and branch names stay plain text, because there is no view to open them in.
- `path:line` opens the file at that line, the way a `read_file` step opens at its start line.
