---
name: User messages cut a running command short
overview: When a user's message goes into a busy agent's running turn, local or cloud, the agent's foreground `run_command` is stopped and its result says a new message interrupted it, so the very next step reads the message. Agent-to-agent inject and harness notices keep waiting for the step, and long waits stay allowed but become interruptible. Both decisions are recorded in the docs.
created_at: 2026-12-06T06:32:48Z
author: 8e37c09852ccd70c5910a3d32ba625782d0b9afa08947abf822bdfdef55c3b05
model: claude/claude-opus-5-5
machine: aura-rus602-8e37
todos:
- id: stop-causes
  content: Split cmd/stop.rs into stop/mod.rs + tests.rs; add StopCause, interrupt_commands, test helpers, notes, exports
  status: pending
- id: cmd-description
  content: Add the interruptible-wait sentence to the run_command description
  status: pending
- id: exec-tests
  content: 'Exec-tools tests: silent sleep interrupted with [INTERRUPTED]; normal command unaffected; user terminal skipped'
  status: pending
- id: local-steer
  content: delivery::steer interrupts the agent's commands (spawn_blocking) when a User message enters the turn
  status: pending
- id: protocol
  content: TurnInput.stop_commands with serde default; regenerate TurnInput.ts; docs/api.md
  status: pending
- id: hub
  content: CloudHub::send_into_turn takes TurnInput; channel, input_frame, follow.rs and hub tests updated
  status: pending
- id: cloud-steer
  content: cloud/steer.rs builds TurnInput with stop_commands for User only, with a unit test
  status: pending
- id: node
  content: 'Node: TurnInputs::send returns bool; interrupt commands on stop_commands; two continuity tests'
  status: pending
- id: app-e2e
  content: 'App tests user_interrupts.rs: sent-now message cuts a silent sleep and is read next step; notices leave commands alone'
  status: pending
- id: docs
  content: follow-ups.md decisions, cli.md busy-agent bullet, changelog fragment
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, focused tests, file-size check, then git_ship
  status: pending
---

# User messages cut a running command short

When a user's message goes into a busy agent's running turn, local or cloud, the agent's foreground `run_command` is stopped and its result says a new message interrupted it, so the very next step reads the message. Agent-to-agent inject and harness notices keep waiting for the step, and long waits stay allowed but become interruptible. Both decisions are recorded in the docs.

## Todos

- [ ] Split cmd/stop.rs into stop/mod.rs + tests.rs; add StopCause, interrupt_commands, test helpers, notes, exports
- [ ] Add the interruptible-wait sentence to the run_command description
- [ ] Exec-tools tests: silent sleep interrupted with [INTERRUPTED]; normal command unaffected; user terminal skipped
- [ ] delivery::steer interrupts the agent's commands (spawn_blocking) when a User message enters the turn
- [ ] TurnInput.stop_commands with serde default; regenerate TurnInput.ts; docs/api.md
- [ ] CloudHub::send_into_turn takes TurnInput; channel, input_frame, follow.rs and hub tests updated
- [ ] cloud/steer.rs builds TurnInput with stop_commands for User only, with a unit test
- [ ] Node: TurnInputs::send returns bool; interrupt commands on stop_commands; two continuity tests
- [ ] App tests user_interrupts.rs: sent-now message cuts a silent sleep and is read next step; notices leave commands alone
- [ ] follow-ups.md decisions, cli.md busy-agent bullet, changelog fragment
- [ ] fmt, clippy -D warnings, focused tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

A message the user types to a busy agent waits in its queue (`delivery::deliver_with_attachments`). Enter on the empty prompt, or Send Now, puts it into the running turn (`delivery::steer_front` → `steer`). The turn's agent loop only reads mid-turn input in its input drain, before the next model call. A foreground `run_command` runs on a blocking thread (`aura-exec-tools/src/fs_tools/cmd/wait`), so a silent `sleep 590` holds the step, and the message with it, until the command ends.

Two pieces already exist and the fix builds on them:

- `aura_exec_tools::stop_commands(agent_hex)` (`cmd/stop.rs`) signals the process group of each foreground command an agent runs. The call then returns what the command printed so far, with a `[STOPPED]` note. Today only the Stop button (`UiEvent::StopCommand`) and the stall sweep use it.
- Cloud turns take mid-turn input via `CloudHub::send_into_turn` → `turn_input` frame → the node's `TurnInputs::send`.

The interrupt delivery mode (agent-to-agent) cancels the turn. The pump's in-flight drain selects on cancellation with `biased;`, so that turn already ends at once. It needs no change.

## Decisions

These go in `docs/follow-ups.md` under a new section, "Messages and running commands".

1. **A user's message that reaches a running turn cuts that turn's foreground command short.** This covers Send Now, Enter on the empty prompt and Send Now on one queue row, for local and cloud members alike. The desktop app and the terminal share this event loop, so both get it. The tool result ends with an `[INTERRUPTED]` note and the `interrupted_by_message` metadata. The model reads the message in the same step.
2. **Agent-to-agent `inject` and harness notices keep waiting for the step,** as follow-ups decision 2 already says: a tool call is never cut for them. `interrupt` already ends the turn at once through cancellation.
3. **A message the user types still waits in the queue by default.** This is the existing design, with its tests (`message_to_a_busy_agent_waits_in_the_queue`) and the queue panel's edit, reorder and remove. Enter again, or Send Now, gets it through at once, and that now also wakes the agent from a long command. The stale "Talking to a busy agent" bullet in `docs/cli.md` gets corrected to match.
4. **Long waits are not capped; they are interruptible.** Builds and test runs legitimately take many minutes, and a cap would push agents into sleep loops. A foreground command now stops for the user's Stop, for a user message, and for a cancelled turn. The `run_command` description gains one sentence: a foreground command stops early when the user stops it or sends a message, and to wait for other agents an agent should end its turn instead of sleeping, because their replies start its next turn. A sleeping coordinator also holds its members' replies.
5. **Only commands an agent's tool call started are cut.** The user's own terminal lines (`! cmd`, registered without a `tool_use_id`), background jobs and a foreground `task` subagent keep running. Stopping a subagent would lose its work, and the user can still press Cancel.

## Phase 1: Stop causes in aura-exec-tools

`cmd/stop.rs` is 396 lines. It becomes `cmd/stop/mod.rs`, and its existing tests, plus `deadline_tests`, move to `cmd/stop/tests.rs`.

- `Running` gets `tool_call: bool`, set from `tags.tool_use_id.is_some()` in `Registration::new`. `stopped_at` becomes `stopped: Option<Stopped>`, holding the instant and a private `StopCause { User, NewMessage }`. The first cause wins, and a second stop still escalates to `SIGKILL`.
- Add `pub fn interrupt_commands(agent_id: &str) -> usize`. It picks only `tool_call` commands, with cause `NewMessage`, through `stop_where(pick, force, cause)`.
- `Registration::annotate` picks the note by cause. `User` keeps `STOPPED_NOTE` and `stopped_by_user`. `NewMessage` adds `INTERRUPTED_NOTE` ("[INTERRUPTED] A new message arrived while this command ran, so it was stopped before it finished. Read the message and answer it first; run the command again only if you still need it. The output above is what it printed until then.") and `interrupted_by_message`.
- Add three `#[doc(hidden)]` helpers for tests in other crates: `command_was_interrupted(agent_id)`, `has_running_command(agent_id)`, and `register_tool_command(agent_id) -> RegisteredCommand`, a fake tool-call command removed on drop, like `register_past_deadline`. Export them, with `interrupt_commands`, from `fs_tools/mod.rs` and `lib.rs`.
- Add the description sentence from decision 4 in `cmd/mod.rs`.

Tests go in `stop/tests.rs`, unix only, as the existing ones are:

- A new message ends a silent `sleep 30` within seconds. The result is not ok, carries `[INTERRUPTED]` and `interrupted_by_message`, and has no `stopped_by_user`.
- A command that finishes normally (`echo done`) is unaffected: no note and no metadata, and an interrupt afterwards returns 0.
- A command registered without a `tool_use_id` (the user's terminal) is skipped by `interrupt_commands` but still stopped by `stop_commands`.

## Phase 2: Local delivery

In `aura-app/src/event_loop/delivery.rs`, `steer` interrupts commands when `sent && source == SteerSource::User`. It calls `aura_exec_tools::interrupt_commands(&agent_id.to_hex())` inside `tokio::task::spawn_blocking`, because it runs `kill`, and logs how many it stopped. The message is queued in the turn before the command is signalled, so the drain after the tool returns holds it.

## Phase 3: Cloud delivery

- `aura_core_protocol::TurnInput` (`client.rs`) gets `#[serde(default)] pub stop_commands: bool`, documented. Older nodes ignore the field; nothing uses `deny_unknown_fields`. Regenerate `bindings/TurnInput.ts` (`cargo test -p aura-core-protocol --all-features`) and document the field in `docs/api.md` next to `turn_input`.
- In `aura-engine-cloud/src/hub`, `send_into_turn(agent, input: TurnInput)`. `StreamedRun::input` and `register_streaming` carry `TurnInput` instead of `String`, and `input_frame(input)` writes it (`follow.rs` line 339). Update `hub/tests/turn_input.rs`, asserting the frame carries `stop_commands`, and `aura-app/src/cloud/hub_e2e_tests/turn_input.rs`.
- In `aura-app/src/event_loop/cloud/steer.rs`, `steered` builds the input through a small `fn turn_input(source, wrapped) -> TurnInput`, with `stop_commands` true only for `SteerSource::User`, and unit-tests it.
- On the node, `TurnInputs::send` (`gateway/session/chat/input.rs`) returns whether the turn took the input. `handle_msg_during_agent_turn` (`chat/mod.rs`) then calls a new `input::interrupt_commands(session)` when `stop_commands` is set. That runs `aura_exec_tools::interrupt_commands(&session.agent_id.to_hex())` on `spawn_blocking`; the turn's kernel is built with `session.agent_id`. Add two tests to `continuity_tests/turn_input.rs`, using `register_tool_command`: an input with `stop_commands` stops the agent's command while the turn runs, and one without leaves it running.

## Phase 4: End-to-end test in the app

Add `event_loop/tests/user_interrupts.rs`, with its `mod` line in `tests/mod.rs`.

- In `tests/provider.rs` `command_reply`, a last message containing "wait silently" runs `run_command` with `{"program":"sh","args":["-c","sleep 30"]}`. The file is 479 lines, so keep it under 500. Use the same fixture setup the "touch a file" tests use so the command runs without an approval.
- `a_message_sent_now_cuts_a_silent_command_and_is_read_next_step`: start "wait silently", poll `has_running_command` until the command runs, queue a message and send `UiEvent::SendQueuedNow`. Within a 10 s timeout the turn ends; `unseen` is empty; and the conversation holds the `[INTERRUPTED]` tool result before the steered user message.
- `a_notice_into_the_turn_leaves_the_running_command_alone`: during a slow turn, with `register_tool_command` held, `deliver_notice` steers a harness notice and `command_was_stopped` stays false. A user message then sent now sets `command_was_interrupted`.

## Docs and changelog

- `docs/follow-ups.md`: the new section and decisions 11 to 15 (the five above).
- `docs/cli.md` line 217: say that a typed message waits in the queue, that Enter again or Send Now puts it into the turn, and that this stops a command the agent is running.
- `docs/api.md`: the `stop_commands` field of `turn_input`.
- `repos/aura-harness/changelog.d/<branch-last-part>.md`: a `Fixed` entry saying a message sent into a busy agent's turn no longer waits behind a long silent command.

## Checks

Run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-exec-tools stop::`
- `cargo test -p aura-core-protocol`
- `cargo test -p aura-engine-cloud turn_input`
- `cargo test -p aura-node turn_input`
- `cargo test -p aura-app user_interrupts cloud::steer messages`
- `bash scripts/check_file_size.sh`

Every function stays under 50 lines. No new dependency is added. Then ship with `git_ship`.
