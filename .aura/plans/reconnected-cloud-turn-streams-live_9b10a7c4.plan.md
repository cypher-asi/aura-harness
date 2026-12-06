---
name: Reconnected cloud turn streams live
overview: After Aura reopens and reconnects to a cloud turn that kept running, the chat should show the turn's thinking and steps live, and fill in the work done while Aura was closed. The fix makes the hub's reattached stream go live even when the node never marks the end of its replay, makes failed attaches visible, and stops the chat dropping reply text after a reload.
created_at: 2026-12-05T22:29:22Z
author: d5c39477d5b41390cbfb0b9dd8435c62ceb6ba9c8577fb8d4f346bfd8099defd
model: claude/claude-opus-5-5
machine: aura-rus498-d5c3
todos:
- id: start
  content: git_start_task for the reconnected-turn fix
  status: pending
- id: repro
  content: Add serve_unmarked test node, streaming-thinking model and restart_live.rs e2e tests; run them on old code and note which fail
  status: pending
- id: settle
  content: 'Hub: end a Quiet replay at the marker or after REPLAY_SETTLE of silence in follow.rs relay; update replay.rs/reopen.rs docs and info logs'
  status: pending
- id: attach-visible
  content: 'Hub: info logs and one chat warning when attaching to the run''s stream fails, with a test'
  status: pending
- id: ui-text
  content: 'aura-ui-terminal: AppendText without a live reply starts one; unit test after LoadConversation'
  status: pending
- id: confirm
  content: Rerun the repro tests (both node kinds) green; fix any further cause they reveal
  status: pending
- id: checks
  content: Changelog entry, fmt, clippy -D warnings, affected crate tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship through the merge queue and report the root cause to COO2
  status: pending
---

# Reconnected cloud turn streams live

After Aura reopens and reconnects to a cloud turn that kept running, the chat should show the turn's thinking and steps live, and fill in the work done while Aura was closed. The fix makes the hub's reattached stream go live even when the node never marks the end of its replay, makes failed attaches visible, and stops the chat dropping reply text after a reload.

## Todos

- [ ] git_start_task for the reconnected-turn fix
- [ ] Add serve_unmarked test node, streaming-thinking model and restart_live.rs e2e tests; run them on old code and note which fail
- [ ] Hub: end a Quiet replay at the marker or after REPLAY_SETTLE of silence in follow.rs relay; update replay.rs/reopen.rs docs and info logs
- [ ] Hub: info logs and one chat warning when attaching to the run's stream fails, with a test
- [ ] aura-ui-terminal: AppendText without a live reply starts one; unit test after LoadConversation
- [ ] Rerun the repro tests (both node kinds) green; fix any further cause they reveal
- [ ] Changelog entry, fmt, clippy -D warnings, affected crate tests, check_file_size.sh
- [ ] git_ship through the merge queue and report the root cause to COO2

<!-- end of generated header: edit below -->

## How a reconnected turn reaches the chat today

When Aura reopens, `follow_unfinished` (`aura-app/src/event_loop/cloud/follow.rs`) calls `CloudHub::follow_turn` (`aura-engine-cloud/src/hub/reopen.rs`). The hub claims the node, copies the record, ends the reconnect console ("Reconnected; its turn runs on."), and then `RunWatch::follow` attaches a socket to the run with `connect_run` (`hub/turn.rs`). That socket starts out **Quiet**: the node first replays the run's history, and the hub must not show that history twice. While the socket is Quiet, the chat gets only `RemoteEvent::Copied`. Copied reloads the chat from the record, and the record grows only when a step ends (a model call or a tool call). The socket goes **Live** only when the node sends the `PROGRESS_REPLAYED` marker (`hub/follow/replay.rs`). At that point `catch_up` sends `CaughtUp` and the replayed tail of the step under way, and then everything that follows.

The screenshot shows the banner and the reconnect console still on screen after 1m 21s of a bare "Thinking…" timer. The chat never reloaded and no thinking block opened. So `CaughtUp` never came, and the hub stayed Quiet for the whole long thinking step. The terminal and desktop UI (the desktop draws the same `aura-ui-terminal` App) show thinking as soon as `StartThinking`/`AppendThinking` arrive, so the events never reached the UI.

## Root cause (to confirm with the reproduction first)

There are two ways the code can stay Quiet in silence:

- **The node never marks the replay end.** This happens with a node from before the marker landed (Dec 3), and a node is never updated while it has a marked turn. `replay.rs` says so in its own words: "A node that sends no marker leaves the socket Quiet to the turn's end". A long thinking step commits nothing to the record, so the chat shows nothing until the step ends.
- **The attach fails quietly.** `RunWatch::attach` retries `run_alive` and `connect_run` for up to 15 minutes. It logs only at debug level and says nothing in the chat, even though the console has already said "Reconnected".

Step one writes end-to-end tests that reproduce the reconnect with a model that streams thinking, using both a node that marks the replay and a node that doesn't. The tests are run on the old code before anything changes. The node without the marker is expected to fail: no `Thinking` ever reaches the chat. If the node *with* the marker also fails, the failing assertion shows where the events stop (hub, `forward`, or UI), and that place is fixed as well. The report states whichever cause the tests confirm.

## Reproduction tests

- In `aura-app/src/cloud/test_node.rs`, add `TestNode::serve_unmarked(dir, provider)`, a node from before the marker. It wraps the real router in an `axum::middleware::map_request` that removes `mark_replay` from the query string, so it never sends `PROGRESS_REPLAYED`.
- Add `aura-app/src/cloud/hub_e2e_tests/restart_live.rs` and register it with `mod restart_live;` in `hub_e2e_tests/mod.rs`. `restart.rs` is already at 424 lines, so the new tests go in their own file. It holds a test model that implements `complete_streaming`. Its first call streams a thinking block one short delta every 100 ms for about 6 s, then asks for one tool call (for example `list_files`). Its second call streams the reply text. The test leaves the turn running the way `left_running` does, restarts the hub, and follows the turn through `forward_followed`, as `follow_in_chat` does. To share that helper, make it `pub(super)` or move it into `hub_e2e_tests/mod.rs`.
- The tests assert that the chat gets `StartThinking` and `AppendThinking` with the thinking text, then `ShowTool` for the tool step, all before `Complete`, and that `CaughtUp` comes before the first thinking event. There is one test for each node kind: marked and unmarked.
- A UI check feeds the chat commands into an `aura_ui_terminal::App`, or it lives in that crate's tests with a scripted command list. It checks that the running thought preview shows the thinking text under the working line after a `LoadConversation` reload.

## Fix in the hub: the replay ends at the marker or at a quiet gap

The node writes its whole history to a new socket in one burst, before any live frame. In `RunWatch::relay` (`hub/follow.rs`), while the socket is Quiet, add a settle timer of `REPLAY_SETTLE` (1 s). Each frame received resets it. When it fires, call `catch_up`, just as the marker does, whichever comes first. This is safe because `go_live` already sends the tail since the last step boundary, and everything before that boundary is in the record that `catch_up` copies first. A marker that arrives after the timer is ignored, as one for a Live socket already is.

`relay` will grow, so move the frame and settle handling into a helper to stay under the 50-line limit. Update the module docs in `replay.rs` and `reopen.rs`: the invariant "a node that sends no marker stays Quiet" becomes "it goes live once its replay settles". Log at info whether a socket went live by marker or by settle, with the replayed count, so the next report can be diagnosed from `aura.log`.

## Make a failing attach visible

In `RunWatch::attach`, raise the failed `run_alive`/`connect_run` logs from debug to info, with the attempt number and the next wait. After the first failure, send one `RemoteEvent::Warning`: "Could not attach to the turn's stream yet: {err}; trying again". The chat then says why it is waiting instead of showing a bare timer. Add a hub test in `aura-engine-cloud` (`hub/tests`), or an e2e test, in which the node refuses the stream at first and the warning is sent once.

## The UI shows whatever it receives

In `aura-ui-terminal/src/app/commands/stream.rs`, `cmd_append_text` drops text when there is no live reply. That happens after any `LoadConversation` mid-reply, for example opening the chat while a cloud reply streams, while `TurnChat` still thinks its stream is open. Make it start a reply, the way `cmd_append_thinking` already starts a thought. A unit test covers `StartStreaming`, `LoadConversation`, then `AppendText`: the text must show. This file is not part of the file-link code another member is editing (`app/file_links`, `chat_links`).

## Finish

- Add `repos/aura-harness/changelog.d/<branch suffix>.md` under "Fixed".
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-engine-cloud`, `cargo test -p aura-app --lib cloud::`, `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`. Then ship with `git_ship`.
