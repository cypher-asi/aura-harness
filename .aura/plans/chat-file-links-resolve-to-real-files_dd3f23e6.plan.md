---
name: Chat file links resolve to real files
overview: 'Clicking a file path in a chat message opens the file it means: an exact path, a path relative to a project under `repos/`, or a unique whole-segment suffix of a real file''s path, with a menu to pick when several match and "not found" only when none does. All in `aura-ui-terminal`, with the tree walk on a background thread.'
created_at: 2026-12-05T21:46:44Z
author: 5d22656be320cfa7a3936470ba86e18ed197f4dd5cd7edfb8bf1774828c8402c
model: claude/claude-opus-5-5
machine: aura-rus493-5d22
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: resolve
  content: 'Add file_links/resolve.rs: segments, exact and project-relative tiers, whole-segment suffix match, ranking and cap, with unit tests'
  status: pending
- id: index
  content: 'Add file_links/index.rs: bounded std walk, background build, lookup, poll and test-only finish, with unit tests'
  status: pending
- id: choose
  content: 'Add file_links/choose.rs and FileLinkState in Pending: waiting lookups, choice dropdown, search root for local and cloud agents'
  status: pending
- id: wire
  content: Rework open_file_link into tiers plus open_resolved; hook anchor, DropdownKind::FileMatch, tick poll, chat_animating, project_of_agent
  status: pending
- id: tests
  content: Move file_links tests to tests/mod.rs and add resolution.rs covering exact, project, suffix, ambiguous, not found, cloud and stale cases
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# Chat file links resolve to real files

Clicking a file path in a chat message opens the file it means: an exact path, a path relative to a project under `repos/`, or a unique whole-segment suffix of a real file's path, with a menu to pick when several match and "not found" only when none does. All in `aura-ui-terminal`, with the tree walk on a background thread.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add file_links/resolve.rs: segments, exact and project-relative tiers, whole-segment suffix match, ranking and cap, with unit tests
- [ ] Add file_links/index.rs: bounded std walk, background build, lookup, poll and test-only finish, with unit tests
- [ ] Add file_links/choose.rs and FileLinkState in Pending: waiting lookups, choice dropdown, search root for local and cloud agents
- [ ] Rework open_file_link into tiers plus open_resolved; hook anchor, DropdownKind::FileMatch, tick poll, chat_animating, project_of_agent
- [ ] Move file_links tests to tests/mod.rs and add resolution.rs covering exact, project, suffix, ambiguous, not found, cloud and stale cases
- [ ] Run fmt, clippy -D warnings, aura-ui-terminal and aura-desktop tests, check_file_size.sh
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Why the user's click failed

The chat turns a path written in prose into an `aura-file:<path>[:line]` link (`renderer/markdown/inline.rs`). The terminal UI and the desktop's native chat both send a click on it to `App::follow_link` (`app/chat_links.rs`, and `ChatAction::OpenLink` through `app/host_chat.rs`), which calls `App::open_file_link` in `app/file_links/mod.rs`.

`open_file_link` asks `workspace_file(path)`, which only does `sandbox.root().join(path)` and checks that this exact file exists inside the agent's workspace. Agents in this monorepo often write a shortened path: `aura-ui-terminal/src/lib.rs` is relative to `crates/ui/`, not to the workspace root. `<root>/aura-ui-terminal/src/lib.rs` does not exist, so the app showed "No file aura-ui-terminal/src/lib.rs in this agent's workspace". On a cloud agent the same join produced `/workspace/aura-ui-terminal/src/lib.rs`, and the machine answered "not found". Nothing ever tried another meaning of the path.

## How a clicked path resolves now

The path is tried in tiers. The first tier with any hit decides, so a better kind of match always beats a looser one:

1. **Exact**: `<root>/<path>` is a file. This is what works today, with a `stat` call.
2. **Project-relative**: `<root>/repos/<project>/<path>` is a file, for each folder under `repos/`. This takes one `read_dir` plus a few `stat` calls.
3. **Unique suffix**: a file whose path from the root ends with the link's path, compared on whole segments. `aura-ui-terminal/src/lib.rs` matches `repos/aura-harness/crates/ui/aura-ui-terminal/src/lib.rs`, but `ui-terminal/src/lib.rs` does not. This tier needs the file list, read off the UI thread (see below).

What a tier's matches do:

- **One match** opens it, as before: a plan as a plan document, any other file in the file view at its line. It goes through `workspace_file` again, so `..` and symlinks still cannot leave the workspace.
- **Several matches** in one tier open a menu listing them, and nothing opens until the user picks one. The menu is the app's standard dropdown (a new `DropdownKind::FileMatch`), drawn from the grid over the chat in the terminal and in the desktop alike. The paths are listed shortest first, then by name, at most 12 of them. When more match, a notice says how many did. The menu opens at the clicked cell. A click from the desktop's native chat carries no cell, so its menu opens at the top-left of the chat text area.
- **No match** shows the existing "No file … in this agent's workspace" warning.

Two kinds of path skip the suffix tier: absolute paths, and paths with a `..`. They are tried as exact paths only, as today.

## Cloud agents

The app cannot walk a machine's tree cheaply, and `CloudHub::exec` would wake the machine. The machine's `/workspace` is a clone of the agent's project, though, and the app knows that project's folder on this computer: `ProjectSummary::folder`, or the channel's `ChannelProjectView::folder`, found through `project_of_agent` (made `pub(super)`). So for a cloud agent the tiers run against that local folder. The relative path they find is asked of the machine as `/workspace/<relative>` through the existing `ask_remote_file`.

When there is no local folder, or nothing matches there, the machine is asked for the path as written, exactly as today. A file that only exists on the agent's branch still opens, and a missing one still says why in the file view. This adds no new events, commands or hub calls.

## Keeping it cheap and off the UI thread

Tiers 1 and 2 make only a handful of `stat` and `read_dir` calls, the same kind of disk access `workspace_file` and the Sandbox tree already make on the UI thread.

Tier 3 uses a file index built on a background thread (`std::thread`, named `aura-file-index`) and kept per root:

- The walk uses only `std::fs` and adds no dependency. It does not follow symlinks.
- It skips `.git`, `target`, `target-agent`, `node_modules`, `aura_data`, `workspaces`, `__pycache__` and `coverage`. It keeps `.aura`, so plans still match.
- It stops at 200,000 files and a depth of 32.
- The result comes back over a `std::sync::mpsc` channel, and `App::tick` (`finish_tick` in `app/redraw.rs`) polls it.
- While a lookup waits, `chat_animating()` reports it, the way `code_coloring()` already does. The desktop then ticks at 50 ms instead of once a second, so the file opens about one tick after the walk ends.
- The index is reused while it keeps answering. A miss on an index older than 5 seconds rebuilds it once, so a file created since is still found.
- Matches from the index are checked with `is_file` before use.
- A wait whose agent has left the screen (its root no longer matches) is dropped, so a late answer never opens a file in another agent's workspace. The choice menu remembers its root for the same reason.

## Code layout

All changes are in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/`, so they stay clear of RUS484's zui move and RUS492's docked panels. Every file stays under 500 lines.

- `file_links/resolve.rs` (new) holds the pure logic. `link_segments` normalises the path: it drops a leading `./` and refuses `..` and absolute paths for the suffix tier. `quick(root, path)` runs tiers 1 and 2 and returns one of none, one, or several. `suffix_matches(files, segments)` and the ranking and cap live here too.
- `file_links/index.rs` (new) holds `FileIndex`, with `walk(root)`, the background build, `lookup(root, segments)` (ready matches, or waiting) and `poll()`. It also has a `#[doc(hidden)]` blocking `finish()` so tests wait on the channel and never sleep.
- `file_links/choose.rs` (new) holds the `FileLinkState` kept in `Pending` (`app/pending.rs`): the index, the waiting link with its root and line, the offered choices with their root and line, and the click anchor. It also holds the `App` methods: `poll_file_lookup`, `finding_file`, `offer_file_choices`, `open_file_choice` and `link_search_root`. The last gives the sandbox root for a local agent, or the local project folder for a cloud one.
- `file_links/mod.rs`: `open_file_link` becomes the dispatcher over the tiers. Today's body moves into `open_resolved(path, line)`. The module docs describe the resolution order and keep the invariants.
- `chat_links.rs`: `open_link_at` notes the clicked cell as the menu anchor before calling `follow_link`.
- `dropdown.rs`: adds the `DropdownKind::FileMatch` arm, which runs `open_file_choice(index)`.
- `redraw.rs`: `finish_tick` calls `poll_file_lookup`.
- `agent_views.rs`: `chat_animating` also returns true while `finding_file()`.
- `files_tree.rs`: `project_of_agent` becomes `pub(super)`.
- `file_links/tests.rs` moves to `file_links/tests/mod.rs`, and new app-level cases go in `file_links/tests/resolution.rs`. Unit tests for the pure resolver and the walk sit in `resolve.rs` and `index.rs`.

## Tests

- **Exact:** the existing tests: `src/a.rs:20` opens at line 20, a plan opens as a plan document, a click in a reply opens its file.
- **User's case:** a temp workspace holds `repos/aura-harness/crates/ui/aura-ui-terminal/src/lib.rs`. Clicking `aura-ui-terminal/src/lib.rs` opens that file, after `finish()` on the index.
- **Project-relative:** `crates/ui/aura-ui-terminal/src/lib.rs` opens the same file without walking: no index is built.
- **Unique suffix, whole segments:** `ui-terminal/src/lib.rs` matches nothing. A unit test of `suffix_matches` covers cases where a segment matches only in part.
- **Ambiguous:** `src/lib.rs`, with `repos/a/crates/x/src/lib.rs` and `repos/a/crates/y/src/lib.rs` present, opens nothing and opens a `FileMatch` dropdown listing both. Running choice 1 opens `.../y/src/lib.rs`. The cap and ordering are unit-tested.
- **Not found:** `nope/zzz.rs` shows the warning once the index answers. `../outside.rs`, `src` (a folder) and the symlink out still refuse with the same notice. The existing test finishes the index before asserting.
- **Cloud agent:** a remote root `/workspace` and a local project folder holding the crate. The click asks the machine for `/workspace/repos/aura-harness/crates/ui/aura-ui-terminal/src/lib.rs`. With no local folder, it asks for the path as written, as today.
- **Stale wait:** a wait whose root changed before the index answered opens nothing.
- **Walk:** it skips `target` and `.git`, keeps `.aura`, and does not follow symlinks.

## Checks and shipping

These run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop` (it drives `ChatAction::OpenLink`)
- `bash scripts/check_file_size.sh`

No dependency changes, so hakari is untouched. A changelog entry goes in `repos/aura-harness/changelog.d/<branch last part>.md` under "Fixed". It ships with `git_ship`.

## Decisions

- **Ambiguity:** let the user choose in a dropdown, and never auto-pick within a tier. The tiers themselves are the "best match" rule: exact, then project-relative, then suffix.
- **Cloud agents:** resolve against the local checkout of the same project instead of adding a machine-side search. A machine-side search would mean a new hub API and might wake the machine.
- **Index lifetime:** build on demand, not on every agent switch, and rebuild only on a miss when the index is older than 5 seconds.
