---
name: Box the Stalled stream-pump outcome
overview: Fix the three clippy::result_large_err errors in aura-agent by moving the payload of StreamPumpOutcome::Stalled into a boxed struct, keeping every field of error context, and report why the lint reached main.
created_at: 2026-12-06T08:47:01Z
author: 7dc9ad8487ced4be005ca84d4956634f028858e94f5e7db991118e7c3bf2d0ce
model: claude/claude-opus-5-5
machine: aura-rus614-7dc9
todos:
- id: start
  content: git_start_task for the fix branch
  status: pending
- id: stall-struct
  content: Add boxed Stall struct and Stalled(Box<Stall>) variant in stream_pump/mod.rs, update Debug
  status: pending
- id: call-sites
  content: Update driver/mod.rs timed_out, attempts.rs settle/record_stall, transport.rs match
  status: pending
- id: tests
  content: Update the three Stalled tests in stream_pump/tests/lifecycle.rs
  status: pending
- id: verify
  content: fmt, clippy -p aura-agent, cargo test -p aura-agent, workspace clippy
  status: pending
- id: ship
  content: Add changelog.d fragment and git_ship; report queue/CI clippy gap
  status: pending
---

# Box the Stalled stream-pump outcome

Fix the three clippy::result_large_err errors in aura-agent by moving the payload of StreamPumpOutcome::Stalled into a boxed struct, keeping every field of error context, and report why the lint reached main.

## Todos

- [ ] git_start_task for the fix branch
- [ ] Add boxed Stall struct and Stalled(Box<Stall>) variant in stream_pump/mod.rs, update Debug
- [ ] Update driver/mod.rs timed_out, attempts.rs settle/record_stall, transport.rs match
- [ ] Update the three Stalled tests in stream_pump/tests/lifecycle.rs
- [ ] fmt, clippy -p aura-agent, cargo test -p aura-agent, workspace clippy
- [ ] Add changelog.d fragment and git_ship; report queue/CI clippy gap

<!-- end of generated header: edit below -->

## What is wrong

`cargo clippy -p aura-agent --all-targets -- -D warnings` (clippy 1.100) fails with three `result_large_err` errors, in `stream_pump/attempts.rs:87`, `stream_pump/driver/drain.rs:65` and `stream_pump/driver/mod.rs:232`. All three return `Result<_, StreamPumpOutcome>`, and the enum grew past clippy's 128-byte threshold when commit bac31dcec ("Retry silent model streams inside the model call") added the `Stalled` variant: an `AgentError` (about 104 to 112 bytes) plus an inline `Option<PartialToolUse>` (three Strings, 72 bytes) plus two byte counters, at least 192 bytes. The other variants were already under the threshold before that commit, so only `Stalled` needs to shrink.

## The fix

Move the payload of `Stalled` into a named struct and box it, in `crates/agent/aura-agent/src/agent_loop/stream_pump/mod.rs`:

```rust
pub(super) struct Stall {
    pub(super) error: AgentError,
    pub(super) partial_tool_use: Option<PartialToolUse>,
    pub(super) text_bytes: usize,
    pub(super) thinking_bytes: usize,
}
// variant: Stalled(Box<Stall>)
```

This keeps every piece of context (the typed timeout error, the open tool input, the byte counts) and makes the variant one pointer, so the enum is bounded by `RetryableTransport` again, which was fine before. Boxing only `partial_tool_use` was considered and rejected: it would leave the variant at roughly 128 to 136 bytes, right on the threshold. The allocation happens only on a stream stall, a rare path, so the cost is nil. No `#[allow]` is added.

Call sites to update:

- `stream_pump/driver/mod.rs` `timed_out` builds `StreamPumpOutcome::Stalled(Box::new(Stall { .. }))`.
- `stream_pump/attempts.rs` `settle` matches `Stalled(stall)` and passes `*stall` fields into `record_stall` (signature can take the `Stall` by value).
- `stream_pump/mod.rs` `Debug` impl prints `Stalled({error:?})` from `stall.error`.
- `agent_loop/transport.rs` splits the or-pattern `RetryableTransport { error, .. } | Stalled { error, .. }` into two arms, both mapping to `LlmCallError::Unavailable(error.to_string())`.
- `stream_pump/tests/lifecycle.rs` (three tests) can't pattern-match through a Box, so they destructure `Stalled(stall)` with `let ... else` and assert on `stall.error`, `stall.partial_tool_use` as before; the assertions stay the same in substance.

## Checks and shipping

Run from `repos/aura-harness`: `cargo fmt --all`, `cargo clippy -p aura-agent --all-targets -- -D warnings`, `cargo test -p aura-agent`, then the full `cargo clippy --workspace --all-targets -- -D warnings` (the aura-agent failure was hiding every crate above it, so new failures may surface; any unrelated one is named in the report, not fixed here). Add `changelog.d/aura-agent-fix-clippy-large-err-variant-rus614.md` under `##### Fixed`, then `git_ship`.

## Why it reached main (for the report)

- The merge queue's checks (`.aura/queue-check.sh`) run only rustfmt, build and test; clippy is left out on purpose (`docs/merge-queue-runner.md` around line 1045: "CI keeps that gate").
- The GitHub CI clippy job (`.github/workflows/ci.yml`) runs `cargo clippy --workspace ...` at the repo root with no `working-directory`, but since the move to `repos/` there is no `Cargo.toml` at the root, so that job cannot lint the harness; and the queue does not wait on GitHub CI anyway. So no gate runs clippy on this crate today.
- The recommendation (not done in this task, since it is a policy and CI change): point the CI jobs at `repos/aura-harness`, or add clippy to the queue's build check sharing its cache, as the doc suggests.
