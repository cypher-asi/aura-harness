---
name: Deterministic member card facts test
overview: The test is flaky because its `totals()` fixture reads the clock on every call, so two "identical" totals can carry different session starts; fix the fixture to use one start, prove it, and ship.
created_at: 2026-12-06T04:19:24Z
author: a542ba13fea91d2de4882b02cb4fd96844469d18fa87834e88afa1b1c70a316e
model: claude/claude-opus-5-5
machine: aura-rus578-a542
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: probe
  content: Show the failure with a temporary start+1 probe, then revert it
  status: pending
- id: fix
  content: Make totals() take started_ms and read the clock once per test
  status: pending
- id: verify
  content: Run the full crate tests, 50 repeats of the test, fmt, clippy and the file-size check
  status: pending
- id: changelog
  content: Add the changelog.d entry
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Deterministic member card facts test

The test is flaky because its `totals()` fixture reads the clock on every call, so two "identical" totals can carry different session starts; fix the fixture to use one start, prove it, and ship.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Show the failure with a temporary start+1 probe, then revert it
- [ ] Make totals() take started_ms and read the clock once per test
- [ ] Run the full crate tests, 50 repeats of the test, fmt, clippy and the file-size check
- [ ] Add the changelog.d entry
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## Why the test is flaky

`an_open_card_updates_live_and_draws_only_for_a_change` in `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/tests/member_card_facts.rs` ends by sending `totals()` twice and asserting the second one draws no frame. But `totals()` builds `started_ms` from `aura_core_types::time::now_ms() - 72 * 60_000` each time it is called. When the two calls land in different milliseconds (likely under the load of a full test run), the second `SetSessionTotals` carries a different `started_ms`.

For an off-screen member with an open card, `process_offscreen_command` in `app/agent_views/offscreen.rs` compares `CardFacts` (which holds the whole `SessionStats`, including `started_ms`) before and after the command and asks for a frame when they differ. A different `started_ms` is a different value, so the app redraws and the assertion "the same totals draw nothing" fails.

## The code under test is right

This is not a race in the app. `SessionStats::restore` in `app/hud/mod.rs` treats a different `started_ms` as a different session (it even resets the compaction count), so redrawing for it is correct. In production a session's start is fixed, and resent totals carry the same `started_ms`. The time dependence is only in the test fixture, so the fix goes there; no app code changes.

## The fix

- Change `totals()` to take the session start: `fn totals(started_ms: u64) -> UiCommand`, and add a small helper `fn seventy_two_minutes_ago() -> u64` that reads the clock once.
- In each test that uses it, read the start once and pass the same value to every `totals(...)` call. `a_member_at_work_shows_its_model_tokens_cost_session_and_branch` and `a_cloud_member_shows_what_its_machine_cost` still get a start 72 minutes back, so "Session  1h 12m" still renders.
- In the flaky test, both final `totals(start)` calls then carry the same start, so the "no frame" assertion holds regardless of timing. No sleeps, no retries.
- Update the doc comment on the fixture to say why the start is passed in.

## Proving it

- Before the fix, show the failure deterministically by temporarily making the second call use `start + 1` (as a millisecond tick would); the test fails. Revert that probe; it is not committed.
- After the fix, run `cargo test -p aura-ui-terminal` (the full crate run), then repeat the single test many times, e.g. a loop of 50 runs of `cargo test -p aura-ui-terminal --lib member_card_facts::`.
- Run `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` and `bash scripts/check_file_size.sh` from `repos/aura-harness`.

## Shipping

Add `repos/aura-harness/changelog.d/flaky-member-card-facts-test-rus578.md` (named after the branch actually in use) with a `### ` title and a `##### Fixed` note saying the member card test no longer fails now and then in a full run. Then `git_ship`.
