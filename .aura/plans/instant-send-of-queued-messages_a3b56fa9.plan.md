---
name: Instant send of queued messages
overview: Make "Send Now" on a queued message the user typed put it straight into the agent's running turn, so it leaves the queue and shows in the chat at once, instead of cancelling the turn and waiting for it to wind down and a new turn to start.
created_at: 2026-12-04T06:37:27Z
author: 64c8e931c111d2530f59bc4a1e1d86f8edcc5b25696d27d8cf9324088d176f92
model: claude/claude-opus-5-5
machine: aura-rus331-64c8
todos:
- id: steer-front
  content: Add steer_front/steerable_text and use them first in delivery::send_queued_now
  status: pending
- id: cloud-shown
  content: Requeue unseen cloud-steered messages as shown in cloud/steer.rs
  status: pending
- id: docs
  content: Update doc comments, docs/cli.md, docs/follow-ups.md and add the changelog entry
  status: pending
- id: tests
  content: Update messages.rs, queue_edits.rs, inbox.rs tests and add the cloud_steer test
  status: pending
- id: verify
  content: Run fmt, clippy, aura-app tests and the file size check
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship and report
  status: pending
---

# Instant send of queued messages

Make "Send Now" on a queued message the user typed put it straight into the agent's running turn, so it leaves the queue and shows in the chat at once, instead of cancelling the turn and waiting for it to wind down and a new turn to start.

## Todos

- [ ] Add steer_front/steerable_text and use them first in delivery::send_queued_now
- [ ] Requeue unseen cloud-steered messages as shown in cloud/steer.rs
- [ ] Update doc comments, docs/cli.md, docs/follow-ups.md and add the changelog entry
- [ ] Update messages.rs, queue_edits.rs, inbox.rs tests and add the cloud_steer test
- [ ] Run fmt, clippy, aura-app tests and the file size check
- [ ] Ship through the merge queue with git_ship and report

<!-- end of generated header: edit below -->

## What causes the delay

"Send Now" in the queued list sends `UiEvent::SendQueuedItemNow` (and Enter on an empty prompt sends `UiEvent::SendQueuedNow`). Both reach `send_queued_now` in `crates/surface/aura-app/src/event_loop/delivery.rs`, which never delivers the message itself. It **cancels the running turn** with `stop_turn` and leaves the message at the front of the queue. Nothing happens to the message until the cancelled turn has wound down and `handle_work_done` (or the cloud's `handle_ended`) starts a new turn from the queue:

- Cancellation only lands where the agent loop checks for it: when the model call or tool call in progress ends.
- After that the turn is torn down (session kept, outcome recorded), and only then does a fresh turn start, with its preamble and prompt preparation, before its first model call.
- For a cloud agent this adds round trips: stop the remote turn, wait for it to end, then submit a new one.

Until the new turn starts, the message stays in the queue panel (the terminal UI only moves it to the front) and is missing from the chat. That gap is the delay the user sees. No polling interval is involved.

Everything needed to take the message into the running turn already exists. `delivery::steer` sends text into a local turn through its `Steering` handle, or into a cloud turn whose node takes input mid-turn (`cloud::steer::steered`). The agent loop drains that input before its next model call, and also when the model stops while input is pending, so the turn carries on with it instead of ending. `Steering::finish` puts messages the model never saw back at the front of the queue, already marked as shown. `UiCommand::UserSteered` adds a user message to the chat mid-stream. Nothing sends it today; it is left over from before typed messages were queued.

## The fix

`send_queued_now` first tries to send the front of the queue into the running turn, and falls back to today's behaviour only when it can't:

```rust
pub(super) async fn send_queued_now(state: &mut LoopState<'_>, agent_id: AgentId) {
    if state.queued.len(agent_id) == 0 {
        return;
    }
    if steer_front(state, agent_id).await {
        return;
    }
    if !stop_turn(state, agent_id).await && !state.hub.is_running(agent_id) {
        start_next(state, agent_id).await;
    }
}
```

A new private `steer_front` in `delivery.rs`:

- It takes the front entry only when it is a message the user typed with nothing a running turn can't take: `Work::Prompt` with `prompt.mentions`, no attachments, `Request::New` and no preamble. A small `steerable_text(&Work) -> Option<&str>` helper decides this.
- It clones the text and calls `steer(state, agent_id, SteerSource::User, &text)`. File mentions are expanded as for any steered user message.
- Only when that succeeds does it `pop_front` the entry. The entry is never popped and pushed back, so a failed attempt leaves the queue, its ids and its order untouched.
- If the entry wasn't already shown, it sends `UiCommand::UserSteered(text)` to the agent's chat. The chat then shows the message at once, splitting a streaming reply around it.
- It reshows the queue with `hud::send_queued`, so the entry leaves the panel at once.

Everything else keeps today's interrupt path: commands, `/compact`, `/build`, messages with attachments, inbox mail and harness notices, a turn that no longer takes input, and a cloud node without mid-turn input. An idle agent has no steering, so its queued work starts at once as before.

`send_item_now` in `ui_events/queue.rs` already moves the chosen entry to the front and then calls `send_queued_now`, so it gets the new behaviour unchanged.

One small consistency fix: `cloud::steer::requeue_unseen` requeues unseen messages with `shown: false`. Today only harness and inbox messages are ever steered into a cloud turn, and `prompt_work` ignores `shown` for those. A user's message sent into a cloud turn is now in the chat already, so this becomes `prompt_work(source, text, true)`, as `lifecycle.rs::handle_work_done` does for local turns. The message then doesn't show a second time when it runs as the next turn.

## Docs and wording

- Update the doc comments of `send_queued_now` and `deliver_with_attachments` (`delivery.rs`), and of `UiEvent::SendQueuedNow` and `SendQueuedItemNow` in `crates/ui/aura-ui/src/events/event.rs`, to describe the new behaviour.
- Update one doc line in `crates/ui/aura-ui-terminal/src/app/queue_panel/actions.rs` ("the running turn is cancelled for it"). No behaviour or layout change there, to stay clear of the UI work other members are doing.
- In `docs/cli.md` (queued messages bullet), say that "Send Now" adds a message to the running turn and stops the turn only for work it can't take.
- In `docs/follow-ups.md`, change the two mentions of interrupt "reusing send now" so they say interrupt uses `delivery::stop_turn`, the path send-now falls back to.
- Add `repos/aura-harness/changelog.d/instant-send-of-queued-messages-rus331.md` (Fixed).

## Tests

All in `crates/surface/aura-app/src/event_loop/tests/`, using the gated mock provider. A "slow" prompt holds the model call until the test adds a permit.

- `messages.rs`: replace `send_queued_now_cancels_the_turn_and_runs_the_message_next` with `send_queued_now_puts_a_typed_message_into_the_running_turn`. Right after the event, the queue holds only "later", the turn is still running (not cancelled), and the agent's UI got `UserSteered("urgent")` and a `SetQueue` without it. After one permit, the turn ends with nothing unseen. Its conversation holds the message under `SteerSource::User.prefix()`, ahead of "later", which runs next.
- `messages.rs`: add `send_queued_now_stops_the_turn_for_work_it_cannot_take`. This is the old cancel test with the front message queued through `message_with_image`, so the fallback path stays covered.
- `messages.rs`: `send_queued_now_starts_the_message_before_the_run_is_written_up` queues its message with `message_with_image`, so it still exercises the cancel path it is about.
- `queue_edits.rs`: `send_queued_item_now_runs_that_item_next` becomes `send_queued_item_now_puts_that_message_into_the_running_turn`, with the same immediate checks: queue is `["older"]`, still running, then "urgent" before "older".
- `inbox.rs`: `a_turn_the_user_stops_leaves_its_report_to_the_next_turn` drops its send-now case, because sending a typed message now no longer stops the turn. Esc and killing the turn row still cover the stop path, and the follow-up interrupt tests cover `stop_turn`.
- `cloud_steer.rs`: add a test that a user message noted as steered into a cloud turn, which the turn never took, runs next without being shown again (no `TurnStarted { prompt: Some(..) }` for it).

## Landing

From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-app` (plus `-p aura-ui-terminal -p aura-ui` for the doc-only edits), and `bash scripts/check_file_size.sh` (`messages.rs` is 409 lines and must stay under 500). There are no dependency changes, so hakari isn't needed. Then ship with `git_ship`.

## Decisions

- **Only messages the user typed are sent into the turn.** Inbox mail queued for the agent has owed-report bookkeeping tied to the turn that takes it up, and harness notices carry topics. Both keep the interrupt path, as do commands and attachments, which a running turn can't take.
- **The safe point stays the agent loop's input drain.** The message reaches the model before its next call, or when the current call or tool batch ends. A long model response isn't aborted, which keeps the conversation valid and the work done so far.
- **No extra persistence for a steered user message.** It is in the running turn's input like any steered message. If the model never saw it, it runs next from the queue. This matches how harness notices are handled today.
