---
name: Fix cloud turn resume after Aura restart
overview: A cloud turn followed after Aura reopens shows one reconnect, catches up from the record, then streams live. Today it shows two reconnect consoles and then only ever reloads from the record, so a step still running on the machine looks frozen.
created_at: 2026-12-03T06:32:46Z
author: f7c64e640b57d0be02d4c126bf9d31d4c17d306e7098d873e50029553986f7b5
model: claude/claude-opus-5-5
machine: aura-rus272-f7c6
todos:
- id: node-marker
  content: 'Node: opt-in `mark_replay` query on /stream and a `replayed` progress frame after history replay, with a test'
  status: pending
- id: protocol-const
  content: 'Protocol: shared constant for the `replayed` progress stage'
  status: pending
- id: hub-reconnect-order
  content: 'Hub: send Reattach Done then RECONNECTED from follow_turn only when the stage began; drop the early status'
  status: pending
- id: hub-live-after-replay
  content: 'Hub: new replay.rs tail buffer; on marker copy, send CaughtUp, flush tail, go Live; connect_run asks for the marker'
  status: pending
- id: app-caught-up
  content: 'App: handle CaughtUp in forward with a forced record reload; split show_tool/failure_hint into tool_view.rs'
  status: pending
- id: tests
  content: 'Tests: e2e quit-mid-turn-reopen through forward, update ending(), reconnect_stages order, follow_tests, replay unit tests'
  status: pending
- id: gates-ship
  content: Run fmt, clippy -D warnings, file-size check and crate tests; add changelog entry; git_ship
  status: pending
---

# Fix cloud turn resume after Aura restart

A cloud turn followed after Aura reopens shows one reconnect, catches up from the record, then streams live. Today it shows two reconnect consoles and then only ever reloads from the record, so a step still running on the machine looks frozen.

## Todos

- [ ] Node: opt-in `mark_replay` query on /stream and a `replayed` progress frame after history replay, with a test
- [ ] Protocol: shared constant for the `replayed` progress stage
- [ ] Hub: send Reattach Done then RECONNECTED from follow_turn only when the stage began; drop the early status
- [ ] Hub: new replay.rs tail buffer; on marker copy, send CaughtUp, flush tail, go Live; connect_run asks for the marker
- [ ] App: handle CaughtUp in forward with a forced record reload; split show_tool/failure_hint into tool_view.rs
- [ ] Tests: e2e quit-mid-turn-reopen through forward, update ending(), reconnect_stages order, follow_tests, replay unit tests
- [ ] Run fmt, clippy -D warnings, file-size check and crate tests; add changelog entry; git_ship

<!-- end of generated header: edit below -->

## What actually happens today

I traced RUS268's evidence through the code. None of the suspects COO2 listed is the cause:

- **The claim does not touch the turn.** `aura node claim --stdin` reaches the running node's claim socket. `CloudNode::apply_claim` (`crates/surface/aura-node/src/cloud_node/mod.rs`) only swaps tokens, plan routes and git files. Nothing is restarted or orphaned.
- **The poller follows the right run.** The follow uses the mark's run id, and the record copy is keyed by agent.
- **The local "Resuming session from checkpoint" writes nothing.** It opens a view session. If it had written to the record, the cursor would sit above the node's head and the copy would report an error. It does neither: the cursor is at 310 and there is no copy error.

There are two real bugs, both in how a followed turn is shown.

**Bug 1: one reconnect is drawn as two.** In `CloudHub::reconnect_for_turn` (`crates/engine/aura-engine-cloud/src/hub/reconnect.rs`), the hub begins the Reattach stage and then at once sends `Status(RECONNECTED)`. In the app, `TurnChat::end_wake` (`crates/surface/aura-app/src/event_loop/cloud/forward.rs`) ends the console on the first non-boot event. So the first console closes with "reattach unfinished". Then `follow_turn` copies the record (about 1.1s) and sends `Reattach Done`, and `show_boot` opens a second console for that late event. That second console is the "reattach 1171ms … Reconnected" row. The wake path has the same flaw: it sends `Reattach Done` without ever beginning the stage.

**Bug 2: a followed turn never streams.** `follow_turn` and every reattach use `Shown::Quiet` for the whole rest of the turn. Quiet throws away text, thinking and tool events, so the chat changes only when record entries are copied. The node commits an entry only when a step finishes. While the machine is inside a long step (a build or test command, a subagent, a long model call), the record stays at 309. The app keeps polling `from_seq=310` every 5s (`MIRROR_EVERY`) and the chat shows "Thinking…" with nothing under it, even though the machine is working. Quiet exists for one reason: a reattached socket first replays the run's history, which may already be in the chat. The hub cannot tell where that replay ends and live events begin.

## The fix

**Mark the end of the replay on the node.** `handle_chat_ws_attach` (`crates/surface/aura-node/src/gateway/session/chat_run/attach.rs`) sends one `Progress` frame with stage `replayed` after the history replay, but only when the client asked for it with `?mark_replay=true` on `/stream/{run_id}` (`run_ws_handler` in `crates/surface/aura-node/src/gateway/handlers/run_ws.rs`). This keeps the label from showing up in other clients, which render unknown stages. The stage name becomes a shared constant in `aura-core-protocol` next to `ProgressMsg`.

**Go live after the marker in the hub.** `connect_run` (`hub/turn.rs`) asks for the marker. In `RunWatch::relay`/`take_frame` (`hub/follow.rs`), a Quiet socket keeps a buffer of the replayed events since the last step boundary (`ModelCallEnd` or `ToolResult`). This logic lives in a new `hub/replay.rs` so `follow.rs` stays under 500 lines. When the marker arrives, the hub does four things in order:

- It copies the record.
- It sends a new `RemoteEvent::CaughtUp`.
- It sends the buffered events of the step under way.
- It treats the rest of that socket as `Shown::Live`.

`Done` and `Failed` still end the turn at once, even mid-replay, so a turn that finished while Aura was closed ends as before. A node too old to send the marker keeps today's Quiet behavior. Any socket that drops goes back to Quiet until its own marker, so a live turn whose stream dropped also streams again after it reattaches.

**Show it in the app.** `forward` handles `CaughtUp` in four steps:

- It closes any open text or thinking blocks.
- It reloads the chat from the record even if the record did not grow. `ChatReload` gets a force flag, and `agents/activate.rs` gets a reader that skips the "already shown" check. Without the forced reload, partial live text from before a drop would be duplicated.
- It renders the events that follow as a live turn does.
- It keeps `from_record`, so the chat is rebuilt from the record once more when the turn ends.

`forward.rs` is at 495 lines, so `show_tool` and `failure_hint` move to a new `cloud/tool_view.rs`.

**Keep one console per reconnect.** `reconnect_for_turn` no longer sends `RECONNECTED`. It returns the node together with whether it began the Reattach stage. `follow_turn` sends `Reattach Done` only when the stage was begun, and only then sends `Status(RECONNECTED)`. Both events come after the catch-up copy, so the single console ends with every stage done. Its row says "Reconnecting" until then.

## Tests that reproduce it

- **Hub, machine and app end to end.** A new test in `crates/surface/aura-app/src/cloud/hub_e2e_tests/restart.rs` uses `placed_slow` with a model slow enough (about 5s) that the turn is still mid-step after the restart. It starts a turn, shuts the hub down as quitting Aura does, restarts it and follows the turn. The events go through the app's `forward` (`forward_marking_waits` widened to `pub(crate)` under cfg(test)). The test asserts three things: exactly one reconnect console begins; `Reattach Done` comes before `RECONNECTED`; and the reply text reaches the chat as `AppendText` after `CaughtUp`, ahead of the end. Without the fix it sees two consoles and no streamed text.
- **Existing restart tests.** `ending()` in `restart.rs` panicked on any text in a followed turn. It now allows text only after `CaughtUp`. The finished-while-closed tests stay as they are: `a_turn_that_ended_while_no_hub_watched_ends_as_its_record_says` in this file, and the carry-on and report tests in `event_loop/tests/inbox_restart_resume.rs`. They keep checking that such a turn shows as finished and that its queued work and reports go out.
- **Stage order.** `hub/tests/reconnect_stages.rs` now expects Reattach `[Started, Done]` before `RECONNECTED`. It also gets a wake-path case that has no Reattach stage at all.
- **Unit tests.** `follow_tests.rs` checks that `CaughtUp` forces a reload, closes open blocks and then shows live text. A `replay.rs` unit test checks that the tail resets at step boundaries and that `Done` mid-replay ends the turn.
- **Node.** A test shows that an attach with `mark_replay` gets the marker after the history, and one without it gets none. If the WebSocket is hard to drive directly, the writer part is made generic over the sink, as `write_live` already is.

## Gates and shipping

Run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-engine-cloud -p aura-node -p aura-app -p aura-core-protocol --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test` on those crates, with the restart and reconnect tests named

The changelog entry goes in `repos/aura-harness/changelog.d/fix-cloud-turn-resume-after-aura-restart-rus272.md`, and the work ships with `git_ship`. RUS268's machine is only read, never written. Its turn should start streaming once Aura runs a build with this fix, provided the node it runs sends the marker. If it doesn't, the follow stays Quiet until the hub updates the node after the turn.

## Decisions

- **The marker is opt-in through a query parameter**, not sent to every client. This avoids a stray "replayed" label in clients that show unknown progress stages.
- **The seam between record and live is the last step boundary.** A commit racing the marker can at worst duplicate or drop one step's items until the turn ends, and the rebuild from the record at the end corrects that.
- **The app gets no separate guard against late boot events.** The cause is the hub's event order, and that is what gets fixed.
