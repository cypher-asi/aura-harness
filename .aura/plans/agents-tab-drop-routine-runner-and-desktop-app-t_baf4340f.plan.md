---
name: 'Agents tab: drop routine runner and desktop-app text'
overview: Runner rows in the AGENTS tab stop showing "Ready on <machine>" and "Starting its cloud runner", and the supervisor's "desktop app" row stops showing "Watching the app" / "Watching; started the app again ...". MEMBERS rows and errors stay as they are.
created_at: 2026-12-05T20:19:59Z
author: c0325ec12a73a143191aded2898d061b4685c82ec7f0374de92697d0f4ebb3d1
model: claude/claude-opus-5-5
machine: aura-rus478-c032
todos:
- id: start
  content: git_start_task for the AGENTS tab routine-text change
  status: pending
- id: runner-title
  content: Add instance_title in programmed/runner.rs and make runner_status join non-empty parts
  status: pending
- id: instance-wire
  content: Use instance_title in next_instance; blank supervisor title while watching; MEMBERS supervisor title from supervisor::title
  status: pending
- id: render-docs
  content: Trim roster detail; update ProgrammedInstance::title doc and docs/programmed-agents.md
  status: pending
- id: tests
  content: Add/adjust tests in programmed/tests (runner.rs, mod.rs)
  status: pending
- id: verify
  content: cargo fmt, clippy, tests for aura-app/aura-ui-terminal/aura-desktop, file-size check
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship
  status: pending
---

# Agents tab: drop routine runner and desktop-app text

Runner rows in the AGENTS tab stop showing "Ready on <machine>" and "Starting its cloud runner", and the supervisor's "desktop app" row stops showing "Watching the app" / "Watching; started the app again ...". MEMBERS rows and errors stay as they are.

## Todos

- [ ] git_start_task for the AGENTS tab routine-text change
- [ ] Add instance_title in programmed/runner.rs and make runner_status join non-empty parts
- [ ] Use instance_title in next_instance; blank supervisor title while watching; MEMBERS supervisor title from supervisor::title
- [ ] Trim roster detail; update ProgrammedInstance::title doc and docs/programmed-agents.md
- [ ] Add/adjust tests in programmed/tests (runner.rs, mod.rs)
- [ ] cargo fmt, clippy, tests for aura-app/aura-ui-terminal/aura-desktop, file-size check
- [ ] Write changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## How it works today

The AGENTS tab (`renderer/agents/roster.rs`, `instance_item`) draws each programmed instance as a row whose detail is `instance.error`, else `instance.title`, after a cloud mark when it runs on a machine. The instance panel (`renderer/programmed.rs`) shows the same title as its `Now` fact, and skips it when it is empty.

The titles are made in `aura-app`:

- A merge runner's title comes from `runner::runner_status(view, says, now)` in `event_loop/programmed/runner.rs`, fed by `Shown::says()` in `event_loop/factory/runner/status.rs`. With nothing under test it says `Ready on <machine>` (state Idle) or `Starting its cloud runner` (state Starting). The same status also feeds the channel's MEMBERS row and the RECENT line written when the state changes.
- The supervisor's instance (label `desktop app`) takes `supervisor::title`, which says `Watching the app` or `Watching; started the app again N times, last at HH:MM after it ...` while it watches. Its MEMBERS row copies `instance.title`.

No RunnerState says `Starting on <machine>`; the starting text on runner rows is `Starting its cloud runner`. The "desktop app starting text" that best fits the user's words is the `desktop app` row's `Watching; started the app again ...` (and plain `Watching the app`). Both are removed from AGENTS rows.

## The change

The instance's `title` becomes "what it does now, when that is more than being up or starting". The routine texts move out of the instance only; MEMBERS rows, errors and RECENT keep them.

- In `programmed/runner.rs`, add `instance_title(view, facts, now) -> String`: it is `runner_status`'s title, but with the hook's says-title left out while the cloud runner is Idle or Starting and not in trouble. Make `runner_status` join its parts with ` · ` and skip empty ones, so a quiet runner with queued merges reads `2 queued`, not ` · 2 queued`. Running merges (`q830 · ...`), `Held: ...`, `Landing on ...`, `... asleep until the next push`, `On this computer ...` and every error stay.
- In `programmed/mod.rs`, `next_instance` keeps using the full `runner_status` for RECENT and the error, and sets `instance.title` from `instance_title`. MEMBERS rows (`set_runner`) are unchanged.
- In `programmed/mod.rs`, `supervisor_instance` leaves `title` empty while `Liveness::Watching`; Stale and Dead keep their titles. `member_rows_with` builds the supervisor's MEMBERS title from `supervisor::title(seen, table.supervisor_liveness)` instead of `instance.title`, so MEMBERS still says `Watching the app`.
- The roster renderer needs no logic change: an empty title gives a local row no detail, and a cloud runner's row keeps only its cloud mark. Trim the detail so the cloud-only case has no trailing space (`format!(...)` then `trim_end`), which keeps rendering identical.
- The panel's `Now` fact disappears for these states on its own (it skips an empty title); `State`, `Where`, `Started` and RECENT still say the same thing. That is accepted, and named in the report.
- Update the `ProgrammedInstance::title` doc comment in `aura-ui/src/events/views/programmed.rs` and the `title` row and supervisor-states table in `docs/programmed-agents.md` to say AGENTS leaves out the routine text while MEMBERS keeps it.

## Tests

- `programmed/tests/runner.rs`: table test for `instance_title` over states: Idle and Starting give an empty title, Idle with one queued gives `1 queued`, Landing and Hibernated keep their text, trouble keeps the error path, and no facts gives `On this computer`. Existing `runner_status` cases must still pass unchanged (they cover the join).
- `programmed/tests/mod.rs`: a runner published with Idle facts has an empty instance title while its MEMBERS row still says `Ready on aura-queue-1`, and its RECENT line still names it. Change the supervisor test to expect an empty title while watching and a MEMBERS row saying `Watching the app`; Stale and Dead tests stay.
- Run `cargo test -p aura-app programmed::`, `cargo test -p aura-ui-terminal` (roster and programmed snapshots), `cargo test -p aura-desktop programmed` and `cargo clippy -p aura-app -p aura-ui -p aura-ui-terminal --all-targets -- -D warnings`, plus `cargo fmt` and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`.

## Shipping

Start with `git_start_task`, add `repos/aura-harness/changelog.d/<branch tail>.md` describing the change, and ship with `git_ship`.
