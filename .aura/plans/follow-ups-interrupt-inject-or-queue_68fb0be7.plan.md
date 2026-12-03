---
name: 'Follow-ups: interrupt, inject or queue'
overview: 'Let a sender choose per message how it reaches a busy member: inject it into the running turn at the next safe point, interrupt the turn and restart on it, or queue it as today. Inject is the default for a follow-up on the work the member is doing, and queue is the default for everything else. All three paths are built from the steering and send-now machinery the harness already has, local and cloud.'
created_at: 2026-12-03T07:15:06Z
author: b22894b3fe936954a25a57779711799ad6f22ba55452e34d7bd9fc48c4c869c6
model: claude/claude-opus-5-5
machine: aura-rus279-b228
todos:
- id: branch
  content: Start the task branch with git_start_task and pull latest main.
  status: pending
- id: mode-type
  content: Add DeliveryMode in aura-exec-traits, re-export it, and add AgentMessage.delivery.
  status: pending
- id: tools
  content: Add delivery to send_to_agent and assign (input, schema, description, fresh refusal, status_of).
  status: pending
- id: side-table
  content: Carry the mode through PeerHooks/send/Envelope into inbox State.deliveries; add aura_ui::inbox::id_of.
  status: pending
- id: default-rule
  content: 'Write inbox/follow_up.rs: mode_for, the follows-up rule, and the Owed.follow_up flag (saved too).'
  status: pending
- id: inject
  content: 'Inject: SteerSource::Inbox, generalized delivery::steer and cloud steer with source, chat line, queue fallback.'
  status: pending
- id: interrupt
  content: 'Interrupt: extract delivery::stop_turn from send_queued_now, push the labelled follow-up to the front, chat line.'
  status: pending
- id: no-partial
  content: Keep injected mail in the outbox until turn_ended (local and cloud), and fold follow-up replies in answer_turn.
  status: pending
- id: prompts-docs
  content: Update COORDINATOR_RULES, module docs, docs/follow-ups.md with Decisions, architecture.md pointer, changelog.
  status: pending
- id: tests
  content: Add tests for all three modes, the defaults, cloud paths, unit pieces; update inbox_mid_turn.rs.
  status: pending
- id: verify-ship
  content: Run fmt, clippy, tests, file-size check, then git_ship.
  status: pending
---

# Follow-ups: interrupt, inject or queue

Let a sender choose per message how it reaches a busy member: inject it into the running turn at the next safe point, interrupt the turn and restart on it, or queue it as today. Inject is the default for a follow-up on the work the member is doing, and queue is the default for everything else. All three paths are built from the steering and send-now machinery the harness already has, local and cloud.

## Todos

- [ ] Start the task branch with git_start_task and pull latest main.
- [ ] Add DeliveryMode in aura-exec-traits, re-export it, and add AgentMessage.delivery.
- [ ] Add delivery to send_to_agent and assign (input, schema, description, fresh refusal, status_of).
- [ ] Carry the mode through PeerHooks/send/Envelope into inbox State.deliveries; add aura_ui::inbox::id_of.
- [ ] Write inbox/follow_up.rs: mode_for, the follows-up rule, and the Owed.follow_up flag (saved too).
- [ ] Inject: SteerSource::Inbox, generalized delivery::steer and cloud steer with source, chat line, queue fallback.
- [ ] Interrupt: extract delivery::stop_turn from send_queued_now, push the labelled follow-up to the front, chat line.
- [ ] Keep injected mail in the outbox until turn_ended (local and cloud), and fold follow-up replies in answer_turn.
- [ ] Update COORDINATOR_RULES, module docs, docs/follow-ups.md with Decisions, architecture.md pointer, changelog.
- [ ] Add tests for all three modes, the defaults, cloud paths, unit pieces; update inbox_mid_turn.rs.
- [ ] Run fmt, clippy, tests, file-size check, then git_ship.

<!-- end of generated header: edit below -->

## What exists today

I checked main and the unlanded branches. No branch adds mid-turn messaging. Main already has every piece this needs, and all of it is in `repos/aura-harness/crates/surface/aura-app/src/event_loop/`:

- **Steering** (`steering.rs`, `delivery.rs::steered`) sends text into a running local turn through `AgentRunnerHandle`. The agent loop drains that input before its next model call, between tool calls and also after a final answer (`needs_follow_up = model_says_continue || has_pending_input`). The append is atomic with respect to cancellation. `Steering::finish` splits what was sent into what the model saw and what it never got. Unseen messages go back to the front of the queue (`lifecycle.rs::handle_work_done`).
- **Cloud steering** (`cloud/steer.rs`) does the same through `CloudHub::send_into_turn`, when the node offers `TURN_INPUT`. `requeue_unseen` runs at `cloud/ended.rs`. The transport already has an end-to-end test (`cloud/hub_e2e_tests/turn_input.rs`).
- **Send now** (`delivery.rs::send_queued_now`) cancels a local or cloud turn, denies pending approvals, and calls `inbox.interrupt`. The stopped turn's owed reports are then parked instead of given up, the factory flow stays where it was (`factory/hooks.rs` `TurnState.interrupted`), and the front of the queue runs next.
- Inbox messages used to be steered. Commit `fd0cf4289` removed that because a chat line shown mid-reply cut the reply off. The same commit fixed the chat, which now streams deltas into the live reply wherever it is, so a mid-turn line is safe again. Since then `inbox/messages.rs::deliver` always queues, and `tests/inbox_mid_turn.rs` pins that behaviour.

The plan adds a per-message delivery choice on top of these pieces. I am not writing a new mechanism.

## The delivery mode

A new enum `DeliveryMode { Interrupt, Inject, Queue }` goes in `aura-exec-traits` (new file `src/delivery.rs`). It uses serde `rename_all = "lowercase"` and is re-exported from `aura-exec-tools`. `AgentMessage` gains `delivery: Option<DeliveryMode>`, which `AgentMessage::new` sets to `None`.

- `send_to_agent` (`aura-exec-tools/src/agents/send_to_agent.rs`) gets an optional `delivery` input, a schema property and a description, and passes it on in the `AgentMessage`. An unknown value fails as invalid arguments.
- `assign` (`inbox/assignments.rs` `AssignArgs`, plus the schema in `subagents/task_tool.rs`) gets `delivery`, which only matters with `to`. `AssignArgs` derives `Default` so the roughly 30 test literals can take `delivery: None` or `..Default::default()`. A `fresh: true` assignment combined with `inject` or `interrupt` is refused: fresh work starts a new conversation, so it can only be queued.
- Hooks that leave this terminal (aura-engine `AgentHooks`, aura-node's cross-agent hook) ignore the field. Mail a cloud member sends from its machine (`MachineMail`, `RemoteMail`) carries no mode and gets the default. Coordinators run on this terminal, so their choice always applies.

## How the mode reaches the event loop

Inbox mail travels as a `Notice`, which is built in about 70 places. Rather than add a field to it, the inbox keeps a side table: `State.deliveries: HashMap<String, DeliveryMode>`, keyed by message id. `Envelope::file` fills it under the inbox lock when a mode was given. `PeerHooks::send_to_peer` and `send` take the extra `delivery` argument. On the loop, `deliver` finds the id from the message's naming line using a new `aura_ui::inbox::id_of(text)`, which has a unit test. The entry is removed once used. A restart loses the table, so mail resent from the outbox gets the default.

## Which mode applies

A new module, `inbox/follow_up.rs`, holds the rule. `mode_for(hub, to, id)` returns the explicit mode if there is one, otherwise the default. The default is **inject** when the message follows up the work the recipient is doing, and **queue** otherwise.

A message follows up that work when the recipient owes this sender a request or assignment that it has started on (`Owed.taken`, or an earlier follow-up that joined it), that hasn't been withdrawn, and one of these holds:
- the new message is in the same thread, meaning the same subject. `send_to_agent` with no subject continues the last subject between the pair.
- it is an assignment, because by the coordinator rules `assign` with `to` is only ever a fix or tweak of the member's task.

A fresh assignment is never a follow-up. A recipient that answers nobody, such as a coordinator, has no owed entry, so it gets queue. Any mode only matters while the recipient has a turn running, either local (`hub.is_running`) or cloud (`state.cloud.is_running`). An idle agent starts on the message right away, exactly as today, and an assignment stays a new task.

`assign`'s result, `status_of`, predicts the mode with the same function and says what will happen: "busy: added to its running turn at its next step", "busy: its turn stops and restarts on this", or the existing queue wording.

## Delivering each mode

`inbox::deliver` (`messages.rs`) is split so that no function exceeds 50 lines. When the member is busy and the mode isn't queue, it hands off to `follow_up`:

- **Inject.** The prompt goes through a generalized `delivery::steer(state, agent, source, text)`, which tries local steering first and then `cloud::steer::steered`. It uses a new `SteerSource::Inbox`, whose one-line prefix ("Follow-up on the work you are on, sent while you were working:") still lets `inbox::fold` fold the message in the chat. The owed entry is marked `follow_up`. The member's chat gets the line `✉ COO2: Footer · added to the running turn`. The factory flow is untouched, because `on_assignment` is not called. If the turn no longer takes input, or the cloud node lacks `TURN_INPUT`, the message falls back to the queue and the chat says so.
- **Interrupt.** The owed entry is marked `follow_up`. The message is pushed to the front of the queue as an urgent `Request::Resume` inbox prompt, with the one-line label "Your last turn was stopped so you read this follow-up first:". The chat shows `✉ COO2: Footer · stopped the running turn to run this now`. The turn is then stopped by a new `delivery::stop_turn`, which is extracted from `send_queued_now` so both use one path. That path covers cloud cancel, approvals, local cancel and `inbox.interrupt`. The chat then shows the existing "Turn cancelled" warning, and the next turn opens on the folded message.
- **Queue.** Unchanged.

## Leaving no partial state

- Injected text enters the conversation only through the agent loop's atomic drain. A message the model never saw comes back unchanged. `Steering::finish` and `cloud::steer` now carry the source, so `prompt_work(SteerSource::Inbox, ..)` requeues it as an urgent inbox prompt at the front, and it is taken up and answered like any message. The cloud `Steered` map becomes `Vec<(SteerSource, wrapped, text)>`.
- An injected message stays in the saved outbox until its turn ends, instead of leaving at delivery. A restart mid-turn resends it rather than losing it. `inbox::saved::turn_ended(hub, agent)` removes it once the turn ends, called from `lifecycle.rs::handle_work_done` and `cloud/ended.rs::handle_ended`. By then a seen message is in the recorded conversation and an unseen one is in the saved queue.
- Interrupt reuses the user's send-now path, so its existing guarantees apply: owed reports are parked rather than given up, the factory flow stays in place, and dangling tool calls are sanitized.
- Replies don't double up. `Owed` gains `follow_up`, which is persisted in `SavedOwed` with a serde default. In `answers.rs::answer_turn`, a follow-up with no todo of its own sends no separate reply when the same turn also answers another request from the same sender; that sender's one report covers it. A follow-up that carries a todo still reports on its own so its todo closes.

## Instructions and docs

- `channels/prompt.rs` `COORDINATOR_RULES`: replace the "A busy member starts what you send…" bullet with when to use each mode. Use inject, the default for a follow-up on its task, for corrections and clarifications. Use interrupt only when the current direction is wrong and every further step is waste. Use queue, the default otherwise, for separate work, which still goes to a new member rather than behind a busy one.
- Tool descriptions for `send_to_agent` and `assign`: the same guidance, the defaults, and that an idle target starts at once whatever the mode.
- New `repos/aura-harness/docs/follow-ups.md` with the design and a **Decisions** section covering: the default rule; inject's safe point being the loop's input drain; the inject fallback to queue; interrupt reusing send-now; fresh plus inject or interrupt being refused; modes not travelling from cloud machines or remote hooks; injected mail kept in the outbox until turn end; and follow-up replies folding into the sender's one report.
- Update the module docs in `inbox/mod.rs` (lines 19-27) and on `messages.rs::deliver`, and add a pointer sentence in `docs/architecture.md` near line 191.
- Add a changelog entry at `repos/aura-harness/changelog.d/<branch tail>.md`.

## Tests

- `tests/inbox_mid_turn.rs`: the existing test sends with `DeliveryMode::Queue` explicitly. A new test checks that a message on a new subject is queued by default.
- New `tests/follow_ups.rs`, using the `SLOW_FOOTER` fixture from `tests/inbox.rs`, with permits added on the gate as needed:
  - default inject: no subject, so the subject continues as "Footer". The running turn's messages hold the follow-up, `unseen` is empty, the queue is empty, the chat line is shown, and exactly one report reaches the coordinator, closing todo 3.
  - explicit inject, and `assign` with `to` injecting by default.
  - interrupt on a local turn: the turn is cancelled, nothing is given up, the next turn opens on the labelled follow-up, and one report goes back.
  - interrupt on a cloud turn (`cloud::follow::mark_running`, then `handle_ended`): the turn is stopped, the reports are parked, and the follow-up runs next.
  - cloud inject without a turn-input node falls back to the queue, with the chat line.
  - an idle member starts at once whatever the mode.
- Unit tests:
  - serde round trip of `DeliveryMode`, including an unknown value;
  - `send_to_agent` forwards `delivery` (`send_to_agent/tests/forwarding.rs`);
  - `assign` refuses fresh plus inject;
  - `aura_ui::inbox::id_of`;
  - the default rule table in `follow_up.rs`;
  - the reply fold in `inbox/tests/answers.rs`;
  - `cloud/steer.rs` requeues an unseen inbox message as an inbox prompt;
  - the outbox keeps an injected message until `turn_ended`;
  - `SavedOwed.follow_up` reads back, and older files read it as false.

## Landing

RUS272's cloud resume work has already landed on main (`cloud/follow.rs`, `cloud/ended.rs`). I'll pull main before shipping and adapt to anything newer. From `repos/aura-harness`, I'll run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-app` and the other changed crates (`aura-exec-traits`, `aura-exec-tools`, `aura-ui`), then `bash scripts/check_file_size.sh`, and ship with `git_ship`. No dependency changes, so `hakari` is not needed.
