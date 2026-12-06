---
name: Deterministic subagent spawn trace test
overview: The spawn test reads the child's run from the trace database while the run is still open and its steps are still on the recorder's writer thread; flush the child's recorder before reading, as production readers of an open run already do.
created_at: 2026-12-05T01:30:02Z
author: 96e099ac73b1ab873ca1963f39cae7acf72e23af61835e6eab2dc88099a05e6b
model: claude/claude-opus-5-5
machine: aura-rus430-96e0
todos:
- id: start
  content: Start a fresh task branch with git_start_task
  status: pending
- id: repro
  content: Loop the test before the fix to try to reproduce the failure
  status: pending
- id: fix
  content: Flush the child's open recorder in spawn.rs before reading the database
  status: pending
- id: loop
  content: Loop the fixed test many times with zero failures
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and cargo test -p aura-app
  status: pending
- id: ship
  content: Ship through the merge queue and report the cause
  status: pending
---

# Deterministic subagent spawn trace test

The spawn test reads the child's run from the trace database while the run is still open and its steps are still on the recorder's writer thread; flush the child's recorder before reading, as production readers of an open run already do.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Loop the test before the fix to try to reproduce the failure
- [ ] Flush the child's open recorder in spawn.rs before reading the database
- [ ] Loop the fixed test many times with zero failures
- [ ] Run fmt, clippy -D warnings, file-size check and cargo test -p aura-app
- [ ] Ship through the merge queue and report the cause

<!-- end of generated header: edit below -->

## What the race is

`spawn_is_recorded_as_a_run_linked_to_its_parent` in `crates/surface/aura-app/src/event_loop/subagents/tests/spawn.rs` dispatches a spawn, then reads the child's latest run straight from the trace database with `aura_agent_trace::db::latest_of` and asserts `trace.scorecard().turns >= 1`.

The scorecard counts `UserPrompt` steps. Those steps travel two different ways into the database:

- Run metadata (title, mode, `spawned_by`) is written to the `DbSink` synchronously: `Traces::start` calls `add_sink`, and `RunRecorder::begin_turn` calls `push_meta` on the caller's thread. That is why the three `meta` assertions always pass.
- Steps are sent with `try_send` to the recorder's writer thread (`aura-agent-trace/src/recorder/writer.rs`), which appends them to the bundle and only then hands the batch to the sinks. Nothing on the dispatch path waits for that: `task_run.rs` never closes the child's run (it stays live in `Traces`), and `trace::end_turn` writes the scorecard through `refresh`, which runs `finish_due` (and its `flush`) on `spawn_blocking`, off the dispatch path.

So when `dispatch` returns, the meta is in the database but the `UserPrompt` step may still be queued on the writer thread. Under load (the merge queue builds and tests in parallel) the test thread wins and sees zero turns.

## Why this is the test, not production

The database is a mirror the recorder fills eventually by design ("Recording never fails or blocks the run"). Every production reader of a run handles that already: `Traces::latest` and `history_of` only read the database for agents with no live run, and `Traces::load` and `Traces::log_of` flush the live recorder and read its bundle when the run is open. The only reader that reads an open run's database copy without flushing is this test. No production change and no changelog fragment are needed.

## The fix

Before reading the database, take the child's open recorder and flush it. `RunRecorder::flush` sends a `Flush` op and blocks on its ack, and the writer sends the pending batch to the sinks before it acks, so after it returns the `UserPrompt` step is in the database. No sleep, no retry.

```rust
let child = result.child_agent_id.unwrap();
// The spawn's run stays open after its turn, and its steps reach the
// database on the recorder's writer thread: flush, as readers of an open
// run do, before reading the database copy.
fixture
    .hub
    .traces
    .recorder(child)
    .expect("the spawn's run is still open")
    .flush();
```

`Traces::recorder` is `pub(crate)`, so the test in the same crate can call it.

## Showing it holds

- Before the change, run the test in a loop (for example 300 runs of `cargo test -p aura-app --lib spawn_is_recorded_as_a_run_linked_to_its_parent`, ideally alongside load such as running the whole `subagents::` module in parallel) to try to reproduce the failure; note whether it reproduced.
- After the change, run the same loop and require zero failures.
- Then run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh` and `cargo test -p aura-app` from `repos/aura-harness`, and ship with `git_ship`.
