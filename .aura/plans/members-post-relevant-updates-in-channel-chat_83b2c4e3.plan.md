---
name: Members post relevant updates in channel chat
overview: Channel members' results, blockers, decisions, findings and merge-queue outcomes show up in the channel chat under their own names. A harness filter enforces the surfacing rule, and the coordinator stops repeating what members already posted.
created_at: 2026-12-04T19:04:48Z
author: c10e2d4c3d757ab6403f8275062a602aa6cb107121642e8aa0a03107c019a9cc
model: claude/claude-opus-5-5
machine: aura-rus385-c10e
todos:
- id: start
  content: git_start_task on a fresh branch
  status: pending
- id: surface-core
  content: 'Add channels/surface: filter, lead_of, merge line, Recent dedupe, unit tests'
  status: pending
- id: post-path
  content: Add post_from_member in chat, pending queue + flush, may_post
  status: pending
- id: result-post
  content: Post assignment results from answers.rs and quote them in the coordinator's reply
  status: pending
- id: merge-post
  content: Post merge landings/failures from send_back
  status: pending
- id: tool-local
  content: 'post_to_channel tool: local executor, offer to members, mode class Invoke'
  status: pending
- id: tool-cloud
  content: 'Cloud path: app_tools slot in aura-engine-cloud and ChannelHubTools, with tests'
  status: pending
- id: prompts
  content: Update COORDINATOR_RULES and member block; adjust prompt tests
  status: pending
- id: integration-tests
  content: Inbox/tool tests for surfaced vs filtered posts
  status: pending
- id: docs
  content: Document rule + Decisions in docs/agents.md, add changelog entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, tests, file-size check, git_ship
  status: pending
---

# Members post relevant updates in channel chat

Channel members' results, blockers, decisions, findings and merge-queue outcomes show up in the channel chat under their own names. A harness filter enforces the surfacing rule, and the coordinator stops repeating what members already posted.

## Todos

- [ ] git_start_task on a fresh branch
- [ ] Add channels/surface: filter, lead_of, merge line, Recent dedupe, unit tests
- [ ] Add post_from_member in chat, pending queue + flush, may_post
- [ ] Post assignment results from answers.rs and quote them in the coordinator's reply
- [ ] Post merge landings/failures from send_back
- [ ] post_to_channel tool: local executor, offer to members, mode class Invoke
- [ ] Cloud path: app_tools slot in aura-engine-cloud and ChannelHubTools, with tests
- [ ] Update COORDINATOR_RULES and member block; adjust prompt tests
- [ ] Inbox/tool tests for surfaced vs filtered posts
- [ ] Document rule + Decisions in docs/agents.md, add changelog entry
- [ ] fmt, clippy -D warnings, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## How it works today

A channel's main chat is its coordinator's chat. It shows the coordinator's own messages, interleaved with channel posts (`ChannelCommand::Post`, drawn from `channels.coordinator_posts`). Posts already carry an author: `PostAuthor::Agent(id)` is rendered with the member's name and code through `post_view` in `channels/chat/mod.rs`. Today the only member-authored posts are replies to the user's `@CODE` mentions (`chat/replies.rs`).

Everything else a member does reaches the channel only through the coordinator. The member's final report goes back as an inbox reply (`inbox/answers.rs`, `reply`). Merge outcomes go to the member (`factory/service/reports.rs`, `send_back`) and as gathered notices to the coordinator (`coordinator_view/notify.rs`). The coordinator then restates all of it in the chat, because `COORDINATOR_RULES` in `channels/prompt.rs` says "What you write goes to the channel: results...".

## Where the rule is enforced (decision)

The rule is enforced in **both** places: in the instructions, and by a filter in the harness that every member post goes through. This is the robust choice: the model is told the rule, but the harness checks it regardless, and the two posts that matter most are made by the harness itself, so they don't depend on the model remembering.

- **Task result (harness-posted).** When a member's turn ends well and its inbox reply answers an **assignment**, the harness takes the opening paragraph of the report (headings, list markers and bold stripped; first one or two sentences; at most 300 characters). It runs that through the filter and posts it under the member's name. Replies to plain requests (`send_to_agent` back-and-forth) are never posted. Stopped or failed work is not posted either, because held-member notes (`troubles.rs`) already cover it. Leads are excluded, since their rules keep their words with their boss.
- **Merge-queue outcome (harness-posted).** When an entry pushed by a channel member lands, or really fails (not cancelled, not superseded: `is_open_failure`), the harness posts one line under the member's name. Examples: `Landed in main: <task title or branch> (#PR).` and `Didn't land in main (#PR): <first line of why>.`
- **Mid-task blocker, decision, needs-user or finding (member-posted).** A new tool, `post_to_channel {kind, text}`, takes `kind` from `blocker | decision | needs_user | finding`, so progress isn't even an option. Local members get it through the kernel executor. Cloud members get it through the hub's tool calls (the same `IntegrationCall` path integrations use) via a new "app tools" slot on `CloudHub`. Results and merge outcomes are not kinds, because the harness posts those.
- **The filter** (`channels/surface/mod.rs`, pure, table-tested) refuses the following, and each refusal tells the model why:
  - empty text;
  - more than 300 characters or more than two sentences;
  - code fences or more than two lines;
  - openers that read as progress or status ("starting", "still working", "working on", "let me", "checking", "status:", ...);
  - a repeat of one of the member's last 32 posts (compared lowercase, letters and digits only).

  Harness posts go through the same repeat check, so the same news is never posted twice.

## Coordinator no longer echoes

- `COORDINATOR_RULES` changes. The line saying the coordinator writes results to the channel is replaced: members post their own results, blockers, decisions, findings and merge outcomes under their names. The coordinator never repeats them. It adds only what no member said (choices across members, overall status, what only the user can do), and says nothing about a report that adds nothing.
- The inbox reply a coordinator gets ends with one line quoting exactly what was posted for the member (`Posted in the channel under RUS385: "..." Don't repeat it.`). The coordinator knows precisely what is already said. The channel digest at its next user turn lists member posts too.
- The member block (`render_member`) tells members that the opening one or two sentences of their final report are posted in the channel under their name, the rest goes only to the coordinator. It also says to use `post_to_channel` once per event mid-task, and never to post progress, status, tool output or logs. The sentence "Keep X to results, blockers and decisions." stays verbatim, because tests assert it.

## Code changes

- New `channels/surface/` module (`pub(crate) mod surface` in `channels/mod.rs`):
  - `mod.rs`: rule docs, `PostKind`, `screen`, `lead_of`, the merge outcome line, and `Recent`, the per-member repeat memory kept on `ChannelChat`.
  - `post.rs`: a pending queue plus `flush(hub)`, which looks up the member's channel off the runtime (`member_channel` in `spawn_blocking`), appends and sends the post to the coordinator's chat. Also `queue_post` (claim, queue, spawn flush when a runtime exists) and `may_post(hub, agent)`, which is true for a joined, non-coordinator, non-lead member.
  - `tool.rs`: the definition, `PostToChannelTool` (local), `ChannelHubTools` (the `HubIntegrations` impl for cloud), and `offer_tool`.
  - `tests.rs`: unit tests.
- `channels/chat/mod.rs`: add `post_from_member(hub, commands, channel_id, coordinator, member, text)`, which stores a `PostAuthor::Agent(member)` post and sends it to the coordinator's chat. Add the `surfaced` field on `ChannelChat`.
- `inbox/answers.rs`: `answer_turn` and `answer_seen` take `&Arc<AgentHub>` (all callers already pass one). For a Done reply to an assignment, call `surface::result_post`, and pass the posted text to `reply`, which appends the quote line to the prompt. Other `reply` callers pass `None`.
- `factory/service/reports.rs` (`send_back`): queue the merge outcome post for the entry's origin agent.
- `subagents/setup.rs` (`agent_turn`): one call to `surface::offer_tool` adds the definition for members, kept whatever the permanent agent's `tools:` list says, like memory tools.
- `harness/kernel.rs`: register `PostToChannelTool`. Re-export it from `event_loop/mod.rs`.
- `cloud/mod.rs` (`attach_app`): `hub.set_app_tools(Arc::new(ChannelHubTools::new(&state.hub)))`. The file is at 497 lines, so the change is a single line.
- `aura-engine-cloud/src/hub/integration_calls.rs`: add the `app_tools` slot and `set_app_tools`. `integration_tools` lists both sources. `start_call` picks the source that offers the tool, falling back to integrations so the existing errors stay. The cloud tool is marked `read_only` so its mode class is Invoke, as for local.
- `aura-agent-kernel/src/policy/check/mode_gate.rs`: classify `post_to_channel` as Invoke. It changes no file, so planning can post a finding.
- `prompt.rs`: rule text changes as above.

## Docs and changelog

- `docs/agents.md` gets a section, "What members post in the channel", with the rule (post / don't post / style) and a **Decisions** list the user can change: where it is enforced, limits, which replies count, merge outcome wording, leads excluded, stopped work not posted, and the tool's mode class.
- `changelog.d/agents-post-relevant-updates-in-channel-rus385.md`.

## Tests

- Filter table: results, blockers and decisions pass; progress, status, logs, code fences, multi-paragraph, too long, empty and repeats are refused. `lead_of` handles headings, bullets, bold, long reports and "(finished without a word)".
- An inbox test: a member's done reply to its assignment queues a post, quotes it in the coordinator's reply prompt, and after `flush` stores a member-authored post and sends `ChannelCommand::Post` to the coordinator's chat. A reply to a plain request posts nothing, and the same report twice posts once.
- Tool tests: a member posts, a coordinator or non-member is refused, and progress text is refused with a reason.
- Engine-cloud tests: app tools are listed next to integrations, and a call routes to whichever source offers the tool.
- Prompt tests: the coordinator rules no longer say it writes results, and the member block mentions `post_to_channel`.
- Finally run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for `aura-app`, `aura-engine-cloud` and `aura-agent-kernel`, and `scripts/check_file_size.sh`, then `git_ship`.

## What could go wrong

- Another member is restyling chat rows at the same time. This change only produces posts through the existing `ChannelPostView`, so no row code is touched.
- `cloud/mod.rs` and `subagents/setup.rs` are near the 500-line limit, so their edits stay one line each, with the logic in `surface`.
- If the merge queue reports conflicts with `prompt.rs` or `answers.rs` edits from other members, pull main and resolve on this branch.
