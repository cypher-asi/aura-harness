---
name: Agent-aware file links in chat
overview: A file path clicked in the chat opens the copy in the checkout of the member it belongs to (its author, or a member named next to it), fetched from that member's cloud machine when needed, falling back to the agent on screen and the project folder, with a notice naming every place looked when nothing is found.
created_at: 2026-12-09T06:51:48Z
author: 2f9d161a85ada66abe1d8cb14ab8a2201be97d9098285db92a58227faa666e2d
model: claude/claude-opus-5-5
machine: aura-rus769-2f9d
todos:
- id: owners-url
  content: FileTarget gains owners; aura-file URL carries `?in=`; explicit `CODE:path` form in identifiers/inline parser
  status: pending
- id: owner-pass
  content: 'Owner pass over laid blocks (terminal) and doc blocks (desktop): sentence-named, author, paragraph-named; author computed per block'
  status: pending
- id: checkouts
  content: Click-time checkouts list and hunt across them (local folders, cloud machines, on-screen, project folder), last suffix tier, clear not-found notice
  status: pending
- id: remote-read
  content: UiEvent::ReadAgentFile / UiCommand::AgentFile in aura-ui and the aura-app handler
  status: pending
- id: prompt-docs
  content: 'Agents'' instructions: file link rule in channel prompts (split prompt.rs constants out)'
  status: pending
- id: tests
  content: 'Tests: local member, cloud member, explicit owner, fallbacks, not-found message, owner rule; fmt, clippy, tests'
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Agent-aware file links in chat

A file path clicked in the chat opens the copy in the checkout of the member it belongs to (its author, or a member named next to it), fetched from that member's cloud machine when needed, falling back to the agent on screen and the project folder, with a notice naming every place looked when nothing is found.

## Todos

- [ ] FileTarget gains owners; aura-file URL carries `?in=`; explicit `CODE:path` form in identifiers/inline parser
- [ ] Owner pass over laid blocks (terminal) and doc blocks (desktop): sentence-named, author, paragraph-named; author computed per block
- [ ] Click-time checkouts list and hunt across them (local folders, cloud machines, on-screen, project folder), last suffix tier, clear not-found notice
- [ ] UiEvent::ReadAgentFile / UiCommand::AgentFile in aura-ui and the aura-app handler
- [ ] Agents' instructions: file link rule in channel prompts (split prompt.rs constants out)
- [ ] Tests: local member, cloud member, explicit owner, fallbacks, not-found message, owner rule; fmt, clippy, tests
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## How links work today

The terminal UI (`aura-ui-terminal`, also drawn by the desktop) turns a path in prose or a code span into an `aura-file:<path>[:<line>]` link. A click (`App::open_file_link`) looks the path up in tiers (as written, under `repos/*`, then by suffix from a file index) inside one folder only: the workspace of the agent on screen, or for a cloud agent its project's folder here, then asks that agent's machine. Nothing knows who wrote the message, so a coordinator's link to a file in RUS765's worktree fails with "No file ... in this agent's workspace".

## Who a link belongs to

Owners are decided when a block is laid out, where the author and the agent links of the text are known, and carried in the link: `aura-file:<path>[:<line>]?in=<owner>,<owner>` (owners are agent ids, or codes from the explicit form). The order, best first:

1. An explicit owner: the agent writes `` `RUS765:path/to/file` `` (code, colon, path; `:line` allowed after).
2. Members named in the same sentence as the path, nearest first (`... at .aura/plans/x.md in RUS765's checkout`).
3. The message's author (a channel post's or inbox message's sender; the chat's agent for its own replies).
4. Members named elsewhere in the same paragraph or list item, nearest first.

At click time the app adds the agent on screen and the project's folder on this computer (the user's checkout, normally on main), drops duplicates, and tries each checkout in turn until one has the file.

## Resolving a checkout

- A local member: its worktree folder (channel member's `workspace.folder`); the existing quick tiers run there and the file opens from it, checked to stay inside it.
- A cloud member: its project folder here is searched for a short path; the machine is asked for what was found, or for the path as written, through a new `UiEvent::ReadAgentFile { agent_id, path }` answered by `UiCommand::AgentFile { agent_id, path, text }`. The app joins the path onto the machine's workspace and the cloud hub refuses anything outside it. A read error, or an asleep machine, moves on to the next checkout.
- The on-screen agent uses the same route, so a cloud agent's own links fall through too.
- After every checkout misses, the suffix index runs in the first checkout with a folder here, as today.
- Nothing anywhere: `No file X in RUS765's checkout, this agent's workspace or the project folder` (each place named, with a machine's reason).

A file from another member's checkout is titled with whose copy it is.

## Documentation for agents

Move `PROVENANCE_RULE` and `CHECKOUTS_NOTE` out of the 500-line `channels/prompt.rs` into a small `prompt_rules.rs`, and add a file link rule given to coordinators, leads and members: a path you write opens in your own checkout; name another member's copy as `` `RUS765:path` ``.

## Decisions

- Owner rule: same sentence first, then author, then the paragraph, chosen so "I changed `a.rs`; RUS768 is on code blocks" still opens the author's copy, while the coordinator's "plan at X in RUS765's checkout" opens RUS765's.
- Explicit form is `CODE:path` in backticks, the shortest form that reads naturally and never collides with `path:line`.
- Reading a member's machine never wakes it; an asleep machine is reported as such and skipped.
- Repo (`owner/repo`) links keep looking only in the on-screen checkout.
