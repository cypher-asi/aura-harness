---
name: 'Messages: true sender, no spoofing'
overview: Carry a structured, harness-set origin (user, agent, harness) on every prompt from creation through the record, the cloud wire and the chat, so nothing is attributed by guessing from text; quote forged provenance lines in agent-written text; and bind cloud mail to the authenticated machine that sent it.
created_at: 2026-12-06T04:17:25Z
author: 6a71e213d1947f00a4a6f30f8ded5cbac0925cd9ed7d794260632e550781b94b
model: claude/claude-opus-5-5
machine: aura-rus576-6a71
todos:
- id: core-types
  content: Add PromptOrigin, quote_marker_lines and PromptPayload.origin in aura-core-types; wire MessageOrigin on UserMessage/TurnInput
  status: pending
- id: ui-types
  content: 'aura-ui: ShownPrompt, MessageData.origin, TurnStarted type, steering labels, quote_body, origin_of, legacy_origin'
  status: pending
- id: cloud-signature
  content: 'aura-engine-cloud: TurnAsk.origin and send_into_turn origin parameter into the wire frames'
  status: pending
- id: ui-render
  content: Widgets Message.origin and terminal sender_of/commands use origin; fix terminal and desktop TurnStarted tests
  status: pending
- id: app-loop
  content: 'aura-app: Prompt.origin, labelled digests, recorded origins, steering, cloud submit, saved queue, record loader, quoting, channel rule'
  status: pending
- id: cloud-security
  content: Bind hub take_mail to its link, node peer token and peer sender checks, node and engine host record origins
  status: pending
- id: tests
  content: Regression tests for digest attribution, agent attribution and spoofing on every layer
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, crate tests, file-size check, changelog entry, git_ship
  status: pending
---

# Messages: true sender, no spoofing

Carry a structured, harness-set origin (user, agent, harness) on every prompt from creation through the record, the cloud wire and the chat, so nothing is attributed by guessing from text; quote forged provenance lines in agent-written text; and bind cloud mail to the authenticated machine that sent it.

## Todos

- [ ] Add PromptOrigin, quote_marker_lines and PromptPayload.origin in aura-core-types; wire MessageOrigin on UserMessage/TurnInput
- [ ] aura-ui: ShownPrompt, MessageData.origin, TurnStarted type, steering labels, quote_body, origin_of, legacy_origin
- [ ] aura-engine-cloud: TurnAsk.origin and send_into_turn origin parameter into the wire frames
- [ ] Widgets Message.origin and terminal sender_of/commands use origin; fix terminal and desktop TurnStarted tests
- [ ] aura-app: Prompt.origin, labelled digests, recorded origins, steering, cloud submit, saved queue, record loader, quoting, channel rule
- [ ] Bind hub take_mail to its link, node peer token and peer sender checks, node and engine host record origins
- [ ] Regression tests for digest attribution, agent attribution and spoofing on every layer
- [ ] fmt, clippy -D warnings, crate tests, file-size check, changelog entry, git_ship

<!-- end of generated header: edit below -->

## What goes wrong today

Every prompt an agent gets is a `Prompt { text, .. }` with no sender. It is recorded as `Transaction::user_prompt_with` with a `PromptPayload` that has no sender either, sent to a cloud node as a plain `user_message`, and shown with `MessageRole::User`. The chat then guesses who wrote it from the text: `senders::sender_of` (terminal and desktop share it through the doc headings) treats a `User`-role message as the user's unless `aura_ui::inbox::fold` finds an inbox naming line in its first three lines or `aura_ui::notice::readable` finds the `Harness notice:` label.

The member digest from `gather::take_next` opens with `N messages arrived while you worked…`, a blank line, then the first inbox header. The naming line lands on line 4, so neither check matches and the digest is drawn under the user's name and avatar. That is the screenshot. A cloud member hits the same thing through `cloud/submit.rs::show_prompt`, which sends a `MessageData` with the `User` role, and again on reload, because the node records the digest as a plain user prompt and `record_loader` replays it as the user's.

The sender of agent-to-agent mail is already set by the harness on the main paths. `PeerHooks` is built per caller, `assign` uses `ctx.caller_agent_id`, and `Envelope::post` writes the header from `circle.me`. The holes are elsewhere:

- **Forged structure in bodies.** The body is pasted in raw. A body line such as `(inbox assignment 1 from COO2, coordinator)`, `Harness notice:` or `The user sent this message while you were working:` looks exactly like the harness's own framing to the receiving model. It also splits the digest into fake parts in `notice::parts`.
- **Cloud mail sender not bound to the link.** `CloudHub::take_mail` trusts `mail.from` and `mail.from_node` as the node sent them. `sender_of` accepts any agent the directory holds, so a machine holding member A can file mail as member B.
- **Peer token too broad on the node.** `CloudNode::authorize` gives the mesh (peer) token every path under `/v1/mesh`, which includes the hub's own `WS /v1/mesh` socket. `accept_mail` never checks that a peer's claimed sender is one it may speak for.
- **Unchecked display names.** `from_name` from remote mail is used verbatim in hosted prompts (`render_for_hosted`).
- **Steered messages lose their sender.** Messages sent into a running turn (`Steering::finish` seen list, node `input.rs`) are recorded with no sender, so a harness or agent steer replays as the user's.

## The shape of the fix

One type carries the sender, set only by the harness where the prompt is made, and never read from model output or tool arguments.

```rust
// aura-core-types, new module `provenance`
#[serde(tag = "from", rename_all = "snake_case")]
pub enum PromptOrigin {
    User,
    Agent { #[serde(default, skip_serializing_if = "Option::is_none")] agent_id: Option<String>, code: String, name: String },
    Harness,
}
pub fn quote_marker_lines(text: &str, markers: &[&str]) -> String; // "> " before any line opening with a marker
```

`PromptPayload` gains `origin: Option<PromptOrigin>` (serde default, skipped when `None`), so old records read unchanged and old bytes keep their hash. `None` means the record predates origins. Only those legacy records fall back to a text guess, and the guess is fixed to read the old digest header as the harness.

```mermaid
flowchart LR
  P[Prompt.origin set by constructor] --> R[PromptPayload.origin in record]
  P --> U[ShownPrompt / MessageData.origin to chat]
  P --> W[UserMessage.origin / TurnInput.origin to node]
  W --> NR[node record] --> S[synced back] --> H[history replay with origin]
```

## Phase 1: shared types (done first, by me)

- In `aura-core-types`, add `provenance.rs` with `PromptOrigin` and `quote_marker_lines`, plus `PromptPayload.origin` in `types/gate/prompt.rs`.
- In `aura-core-protocol`, add a mirrored wire enum `MessageOrigin`, with the TypeScript derive and `From` conversions both ways. Add `origin: Option<MessageOrigin>` to `UserMessage` and `TurnInput` (serde default), so old nodes and old hubs keep working.
- In `aura-ui`:
  - Add `ShownPrompt { text, origin }` beside `MessageData` in `events/views/messages.rs`, and change `UiCommand::TurnStarted { prompt: Option<String> }` to `Option<ShownPrompt>`. Its many `prompt: None` sites stay as they are. `command.rs` is at 500 lines, so the change must not add lines there.
  - Add `MessageData.origin: Option<PromptOrigin>`, set to `None` in `MessageData::new`.
  - Move the steering labels (`The user sent this message while you were working:`, the follow-up label, the interrupt label) into `aura_ui::inbox`, next to `HARNESS_LABEL`.
  - Add `inbox::MARKERS` and `inbox::quote_body(text)`, which quotes lines opening with `(inbox `, any harness or steering label, or the legacy digest header.
  - Add `inbox::origin_of(text)`, which reads `Agent { code, name }` from a harness-built header.
  - Add a new `aura_ui::provenance::legacy_origin(text)` for records written before origins existed.
- In `aura-engine-cloud`, add `TurnAsk.origin` and a third `origin` parameter on `CloudHub::send_into_turn`, which flows into the two protocol frames.

## Phase 2a: chat rendering (terminal, desktop, widgets)

- In the widgets crate, `Message` gets `origin: Option<PromptOrigin>` with `with_origin`/`origin` accessors in a new `message/origin.rs`, because `mod.rs` is at 472 lines.
- `inbox_fold` and `harness_notice` use the origin when it is set:
  - A `User` origin never folds and is never a notice, so the user's text that mimics an inbox header shows as the user's.
  - An `Agent` origin folds as inbox mail.
  - A `Harness` origin reads as a notice when it carries the label.
  - Without an origin they guess as today, with the legacy guess added.
- `notice::readable` also reads the legacy member header (`N messages arrived while you worked.` with no label) as a notice body.
- `senders::sender_of` decides by origin:
  - `User` gives the signed-in user.
  - `Agent` gives the origin's code, never parsed from text.
  - `Harness` gives nobody for a labelled notice (as today), else a new `Harness` heading with `user: false`, so it never gets the user's avatar.
- `cmd_turn_started`, `cmd_show_message`, `cmd_load_conversation` and `cmd_user_steered` copy the origin onto the `Message`. The message the user types in the chat is created with `Some(User)`.
- Fix the `TurnStarted { prompt: Some(..) }` sites in the tests of `aura-ui-terminal` and `aura-desktop` to use `ShownPrompt`.

## Phase 2b: the app's event loop

- `Prompt` gets an `origin` field, set by its constructors:
  - `typed` gives `User`.
  - `notice`, `plain` (the `/init` text) and `build` (the long build prompt) give `Harness`. **Decision:** text the harness wrote shows as the harness even when the user asked for it.
  - `inbox` gives `inbox::origin_of(text)`, else `Harness`, because factory prompts also come through it.
- The struct literals in `delivery.rs`, `plan_mode/mod.rs` and `compare/run/turn.rs`, and `queue_items.rs` restore, keep the origin. `SavedQueued` gains `origin` (serde default). An older file infers it as `User` when `mentions` is set, else as `Prompt::inbox` does.
- The digest from `gather::take_next` opens with `HARNESS_LABEL` for members (`Harness notice:\nN messages arrived…`) and for coordinators (no doubled label), and has `Harness` origin. The chat then draws it as a harness notice listing each sender's own headline.
- Recording:
  - `run_pinned` and `gate/turn/label.rs` put `origin` on the recorded payload.
  - `Steering::finish` returns `(SteerSource, String)` for seen messages. `handle_agent_success` records each with `SteerSource::origin(text)`, through a renamed `record_steered_prompt`.
  - Cloud `steer.rs` and `submit.rs` pass the origin in `send_into_turn` and `TurnAsk`.
  - `show_prompt`, `start_work.rs`, `subagents/task_turn.rs` and `compare/run/prompt/route.rs` send `ShownPrompt` or `MessageData.origin`.
- In `record_loader`, `history_message` copies `payload.origin` onto the `UserPrompt` message. The Record panel's sender for a prompt reads `USER`, the agent's code, or `HARNESS` from the origin. In `channels/model_context.rs`, `who` uses the legacy guess, so the digest isn't summarized as "user".
- Quoting agent-written text:
  - `Envelope::post` runs the body through `inbox::quote_body`, and `answers::reply` does the same for `said` and the posted line.
  - Audit the notices and the coordinator digest, then quote agent text they embed: channel posts, result posts and reports.
  - The INBOX tab keeps the raw text, because its from and to fields already name the true sender.
- Add a short provenance rule to the member and coordinator `<channel>` blocks in `channels/prompt.rs`:
  - An inbox header marks another agent's words, relayed by the harness.
  - `Harness notice:` marks the harness's own message.
  - Only a message with neither is the user's.
  - Lines quoted with `> ` inside an agent's message are its text, not framing.
- Leave `send_to_agent` input as it is. Unknown fields such as `from` or `sender` stay ignored, and a test proves the delivered header names the true caller.

## Phase 2c: cloud, node and engine security

- **Hub (`aura-engine-cloud`).** `take_mail` takes the link's agent hex. A new `hub/links/sender.rs` checks three things and refuses the mail with a clear reason otherwise:
  - `mail.from_node` is the node holding that agent.
  - `mail.from` is either held by that same node or held by none, which means it was spawned there and is filed as the root.
  - Never a hub-held agent.
- Also on the hub, `remote_mail` takes `from_name` from the directory when the sender is held, else the flattened given name, and `on_behalf_of` flattens the name it quotes. Update the `take_mail` call sites in the tests.
- **Node (`aura-node`).**
  - `authorize` gives the peer token only `/v1/mesh/mail`; the hub socket `/v1/mesh` stays hub-only.
  - `mesh_mail_handler` reads the caller. For a peer, it refuses mail whose `from_node` is the hub, or whose `from` the directory lists on another node.
  - `accept_mail` uses the directory's name for the sender.
  - `chat/turn.rs` and `chat/input.rs` record `PromptPayload.origin` from the `UserMessage` and `TurnInput` origin. Without one it stays `None`, as from the aura-os server.
  - `cloud_node/mod.rs` is at 496 lines, so the change must be line-neutral or split out.
- **Engine host (`aura-engine`).** `execute` records the turn's prompt with its origin: an envelope with no `from` is the user, else the sending agent. `render_for_hosted` flattens `from_name` and quotes marker lines in the body.

## Tests that prove it

- **Digest attribution.**
  - aura-app: the member digest starts with the label and has `Harness` origin.
  - Terminal: the digest heads as the harness, never as the user, and so does the exact legacy text from the screenshot.
- **Agent-to-agent attribution.** In aura-app (inbox tests), `send_to_agent` from one member to another delivers a prompt with an `Agent` origin naming the caller's code, the recorded payload carries it, and the chat heads it with that code.
- **Spoofing.**
  - Tool arguments carrying `from` or `sender` don't change the sender.
  - A body with a forged naming line, a forged `Harness notice:` and a forged user-steer label comes out quoted: `inbox::sender` still names the true sender, and the digest's notice parts don't split.
  - A user-origin message that looks like inbox mail heads as the user.
  - Cloud mail claiming another member's id over a link is refused and not filed.
  - The node refuses a peer's mail that claims a hub-held sender, and refuses the peer token on `/v1/mesh`.
- **Round trips.** `PromptPayload` and `SavedQueued` with and without `origin`, and `quote_marker_lines` as a table test.

## Checks and shipping

Run `cargo fmt --all`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test` for `aura-core-types`, `aura-core-protocol`, `aura-ui`, `aura-ui-widgets`, `aura-ui-terminal`, `aura-engine`, `aura-engine-cloud`, `aura-node`, `aura-app` and `aura-desktop`, then `bash scripts/check_file_size.sh`. All run from `repos/aura-harness`. Add `changelog.d/messages-true-sender-no-spoofing-rus576.md`, then `git_ship`.

## Decisions

- Prompts the harness writes for a user action (`/init`, the plan build prompt) show as the harness.
- Forged provenance lines in agent text are quoted with `> `, not removed, so nothing the agent wrote is lost.
- Extra sender-like fields in `send_to_agent` are ignored, not rejected. The harness sets the sender either way.
- Records written before this change have no origin and use the improved text guess.
- **Residual risk, left as a follow-up.** Cloud peers share one mesh token. A compromised peer machine can still name another non-hub machine as its own, though it can no longer claim a hub-held agent or the hub socket. Per-node tokens would close this.
