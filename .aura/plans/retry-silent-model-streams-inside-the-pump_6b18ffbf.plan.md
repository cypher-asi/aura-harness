---
name: Retry silent model streams inside the pump
overview: A model stream that goes silent for 90 s currently fails the whole cloud turn, and the app then retries it 1 to 2 minutes later with a "carry on" prompt. This change retries the stall inside the same sampling request within seconds, gives tool input that is still being generated room to stay quiet, and records the findings in aura-agent's docs.
created_at: 2026-12-06T06:21:54Z
author: 048592c4c09c77713509622e713b3af272b9a7c7c41e9a78d567ca70cae8c5ae
machine: local
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: completed
- id: driver
  content: 'Driver: stalled stream without admitted tools becomes retryable; 240 s allowance while a tool block is open; timeout box names the open tool'
  status: completed
- id: attempts
  content: 'Attempts: stall cap of 2, ''went silent'' retry text, tokio Instant for attempt clock'
  status: completed
- id: tests
  content: 'Paused-clock tests: driver outcomes in lifecycle.rs and loop-level silent_stream.rs (retry, cap, no replay after tool, lower effort)'
  status: completed
- id: docs
  content: Fix stream_event_timeout doc, add Silent streams section to stream_pump module docs, add changelog.d entry
  status: completed
- id: verify-ship
  content: fmt, clippy, aura-agent tests, file-size check, git_ship and see it land on main
  status: completed
---

# Retry silent model streams inside the pump

A model stream that goes silent for 90 s currently fails the whole cloud turn, and the app then retries it 1 to 2 minutes later with a "carry on" prompt. This change retries the stall inside the same sampling request within seconds, gives tool input that is still being generated room to stay quiet, and records the findings in aura-agent's docs.

## Todos

- [x] Start the task branch with git_start_task
- [x] Driver: stalled stream without admitted tools becomes retryable; 240 s allowance while a tool block is open; timeout box names the open tool
- [x] Attempts: stall cap of 2, 'went silent' retry text, tokio Instant for attempt clock
- [x] Paused-clock tests: driver outcomes in lifecycle.rs and loop-level silent_stream.rs (retry, cap, no replay after tool, lower effort)
- [x] Fix stream_event_timeout doc, add Silent streams section to stream_pump module docs, add changelog.d entry
- [x] fmt, clippy, aura-agent tests, file-size check, git_ship and see it land on main

<!-- end of generated header: edit below -->

## What the evidence shows

The error comes from the node's streaming pump in `aura-agent` (`agent_loop/stream_pump/driver/mod.rs`, `next_stream_step`). Every `stream.next()` is wrapped in `timeout(stream_event_timeout)`, which defaults to 90 s (`AgentLoopConfig::for_agent`; cloud nodes use that default). Each SSE frame resets the timer: pings, `message_start`, and text, thinking and tool-input deltas all arrive as events. So the timeout covers both the wait for the first frame after the response headers and every gap between frames. The headers have their own limit in `aura-model` (`send_within_timeout`, `AURA_MODEL_TIMEOUT_MS`, 300 s). The SSE layer also has a 300 s idle timer, but the 90 s pump timer always fires first.

The stall happens upstream of the node's pump, not in the hub. The error text is the node's own ("node … turn failed"), so the hub only relays it. `tokio::time::timeout` polls the stream before it checks the deadline, so a starved runtime cannot cause a false timeout. Headers did arrive, so the request was accepted and the response had started. Two causes remain: the API (or boxd's proxy) went quiet mid-response, or the silence was legitimate. Anthropic's streaming docs promise no ping cadence ("any number of ping events"). The docs also say that by default the API buffers each tool-input key and value until it is complete, so "there might be delays between streaming events while the model generates a value". Only `write_file` and `edit_file` opt into `eager_input_streaming`. Long string inputs to `task`, `run_command`, `create_plan` and `send_to_agent` are buffered. The comment on `stream_event_timeout` claiming a 10 to 15 s ping cadence is wrong.

The pattern points to a repeatable cause rather than a dead connection. The hub's `swarm.jsonl` shows RUS600's turn failing after 625 s (05:55:51 to 06:06:21), and its "carry on" retry failing the same way after 317 s (06:07:30 to 06:12:47). Each turn made progress first, then stalled at roughly the same point. That fits the model regenerating the same long buffered tool input, or the same long quiet thinking stretch. Neither is fixed by waiting and asking it to carry on. The hub logs go back to 2 Dec 21:42 and show only these two occurrences, both on RUS600, with no local agents affected. The node's own log (`/var/log/aura/node.log`, read through boxd exec) is out of reach from here. Its timeout box names the stalled phase, and RUS600's coordinator can read it with its machine-log tool.

## Why it costs so much today

The pump already retries an interrupted stream cheaply. A transport cut (`TransportClosed`) or a cut inside a tool block (`StreamAbortedWithPartial`) is retried in `stream_pump/attempts.rs` with a 250 ms backoff, a `StreamReset`, and one step lower thinking effort once the attempt has run 60 s or more (`effort_after_cut`). The SSE layer's own 300 s idle timeout lands on that same retry path. The pump's 90 s timeout does not: `timed_out` returns `StreamPumpOutcome::Error(StreamTimeout)`, which ends the turn. The app's recovery (`aura-app/src/event_loop/recover`) then holds the agent for 1, 2 and then 4 minutes and sends a new "Carry on where you left off" turn. That turn keeps the conversation, so tools are not re-run, but the model re-orients and re-checks first, as RUS600 spent about 200 s doing. The retry also keeps the same thinking effort.

## Connection reuse and RUS595

The retry never reuses the stuck connection. `reqwest` is built without the `http2` feature (workspace `Cargo.toml` and workspace-hack), so each stream has its own HTTP/1.1 connection. When the pump drops a response body it has not finished reading, hyper closes that connection instead of returning it to the pool. A dead kept-alive connection would fail at send or at the headers, as a `Request` error or a header `Timeout`, which are already retried. It would not show up as a stream event timeout. RUS595's `ClientSlot` and `drop_connections` only renew connections when the plan routes change or after a 401 through the proxy. That complements this fix but does not affect it, so no dependency on that branch.

## The change

All code changes are in `crates/agent/aura-agent`.

- **Retry a silent stream in the pump.** In `driver/mod.rs`, `timed_out` returns `RetryableTransport { error: AgentError::StreamTimeout, .. }` when no completed tool call was admitted in this stream. This uses the same safety rule as `interrupted_outcome`. After a tool was admitted, it stays `Error(StreamTimeout)`, because tools may have side effects. The retry reuses `Attempts`: backoff, `StreamReset`, and the lowered effort.
- **Cap stall retries.** In `attempts.rs`, count stalled attempts and allow at most `MAX_STALL_RETRIES = 2` per sampling request, even when `AURA_LLM_MAX_RETRIES` allows 8. A stream that keeps going quiet then surfaces the same `StreamTimeout` as today after about 4.5 minutes, and the app's recovery takes over. `what_failed` says "The model stream went silent" for a stall.
- **Allow more silence while tool input streams.** While a `tool_use` block is open (`open_tool` is set), the gap allowed is `max(stream_event_timeout, TOOL_INPUT_SILENCE)`, with `TOOL_INPUT_SILENCE = 240 s` as a constant in the driver. This is below the SSE idle timer, and the local backend's 600 s still wins through `max`. Outside a tool block the 90 s default stays. `elapsed_ms` reports the gap that was actually used.
- **Name the open tool when it stalls.** `console::StreamTimeoutView` gains the open tool's name, and the timeout box prints it, so the next node log says what the model was writing.
- **Make the attempt clock testable.** `attempt_started` and `last_cut` switch from `std::time::Instant` to `tokio::time::Instant`, which behaves the same in production. With this, a paused-clock test can see the effort drop.

## Tests

All tests use tokio's paused clock (`start_paused = true`), with no real sleeps.

- In `stream_pump/tests/lifecycle.rs`, update `pump_stream_event_timeout_surfaces_typed_error`: a silent stream with no tools gives `RetryableTransport` carrying `StreamTimeout`. A silent stream after a completed tool stays `Error(StreamTimeout)`. A 120 s gap inside an open tool block completes. A gap over 240 s inside a tool block times out with `elapsed_ms == 240_000`.
- In a new file `streaming_tests/silent_stream.rs`, add a `DisconnectKind::Silent` to `DisconnectProvider`: partial text, then `stream::pending()`. Test that a silent stream is retried in the same turn (two calls, a `StreamReset`, a retry progress line saying it went silent, no `llm_error`). Test that a stream that is always silent stops after the stall cap (three calls, `llm_error` names the stream event timeout). Test that silence after a completed tool is not replayed (one call). Test that the retry asks for one step lower thinking effort, using captured request efforts.

## Docs and changelog

- Rewrite the `stream_event_timeout` doc in `agent_loop/config.rs`. It should say what the timeout measures, drop the ping-cadence claim, and explain the tool-input allowance.
- Add a "Silent streams" section to the module docs in `stream_pump/mod.rs`. It covers where the timeout lives, what it measures, the documented legitimate silences, retry and cap behaviour, why the retry cannot reuse the stuck connection, and where to look next: the node log's timeout box, which names the phase and open tool.
- Add `repos/aura-harness/changelog.d/<branch>.md`.

## Checks and shipping

From `repos/aura-harness`, run the following, then `git_ship`, and follow the queue until the branch is on main.

- `cargo fmt`
- `cargo clippy -p aura-agent --all-targets -- -D warnings`
- `cargo test -p aura-agent stream`
- `cargo test -p aura-agent`
- `bash scripts/check_file_size.sh`

## Decisions

- The stall cap is 2 retries per sampling request. That is 3 attempts with effort stepping down, about 4.5 minutes in the worst case, before the app's minute-scale recovery.
- The tool-input allowance is a 240 s constant, not a new `AgentLoopConfig` field, so no constructor across the workspace has to change.
- Turning on `eager_input_streaming` for every tool, which would remove the buffering silence at its source, is left as a follow-up. It changes the wire contract for every tool and is not needed once the timeout tolerates the documented buffering.
