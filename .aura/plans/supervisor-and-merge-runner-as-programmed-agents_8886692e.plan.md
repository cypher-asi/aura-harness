---
name: Supervisor and merge runner as programmed agents
overview: 'Add the idea of a programmed agent: a permanent agent whose behavior is code. Supervisor and merge-runner become two of them in the roster the AGENTS tab reads. Each running supervisor or runner becomes an instance with a code, a state, where it runs, when it started and a log, shown in AGENTS in both the terminal and desktop UIs. Phase 1 ships the model and the app side, phase 2 the UI.'
created_at: 2026-12-04T20:05:36Z
author: a4bba9e596686404b4c043d0b68842107879ea045163ac42be5a9c3890bf1dab
model: claude/claude-opus-5-5
machine: aura-rus396-a4bb
todos:
- id: ui-model
  content: 'aura-ui: rename SystemMember to ProgrammedAgent, add ProgrammedInstance/state/place, definition flag, SetProgrammedInstances, Programmed event, RunnerRow.code'
  status: pending
- id: app-module
  content: 'aura-app: new event_loop/programmed module (table, definitions, runner state mapping, supervisor env + journal), shrink channels/system.rs'
  status: pending
- id: app-wiring
  content: Wire definition_summaries, show_opening, service publish, hook key/started_ms/facts, per-instance Stop, HOST code and button removal, supervisor STARTED_AT
  status: pending
- id: term-phase1
  content: 'Terminal/desktop phase 1: store instances, no Start/Edit/Delete for programmed, skip in /spawn and picks, router slot'
  status: pending
- id: docs-phase1
  content: Write docs/programmed-agents.md, update runner docs, changelog entry
  status: pending
- id: ship-phase1
  content: Run fmt, clippy, file-size, tests; git_ship phase 1
  status: pending
- id: agents-rows
  content: 'Phase 2 (git_start_task): AGENTS roster rows for programmed definitions and instances, hover, click, scroll'
  status: pending
- id: instance-panel
  content: DetailView::Instance panel, instance menu with Open/Stop, supervisor MEMBERS row opens it
  status: pending
- id: ui-tests
  content: Terminal renderer tests, updated system member tests, desktop snapshot test
  status: pending
- id: ship-phase2
  content: Design-system decision, docs, changelog; checks; git_ship phase 2
  status: pending
---

# Supervisor and merge runner as programmed agents

Add the idea of a programmed agent: a permanent agent whose behavior is code. Supervisor and merge-runner become two of them in the roster the AGENTS tab reads. Each running supervisor or runner becomes an instance with a code, a state, where it runs, when it started and a log, shown in AGENTS in both the terminal and desktop UIs. Phase 1 ships the model and the app side, phase 2 the UI.

## Todos

- [ ] aura-ui: rename SystemMember to ProgrammedAgent, add ProgrammedInstance/state/place, definition flag, SetProgrammedInstances, Programmed event, RunnerRow.code
- [ ] aura-app: new event_loop/programmed module (table, definitions, runner state mapping, supervisor env + journal), shrink channels/system.rs
- [ ] Wire definition_summaries, show_opening, service publish, hook key/started_ms/facts, per-instance Stop, HOST code and button removal, supervisor STARTED_AT
- [ ] Terminal/desktop phase 1: store instances, no Start/Edit/Delete for programmed, skip in /spawn and picks, router slot
- [ ] Write docs/programmed-agents.md, update runner docs, changelog entry
- [ ] Run fmt, clippy, file-size, tests; git_ship phase 1
- [ ] Phase 2 (git_start_task): AGENTS roster rows for programmed definitions and instances, hover, click, scroll
- [ ] DetailView::Instance panel, instance menu with Open/Stop, supervisor MEMBERS row opens it
- [ ] Terminal renderer tests, updated system member tests, desktop snapshot test
- [ ] Design-system decision, docs, changelog; checks; git_ship phase 2

<!-- end of generated header: edit below -->

## How it works today

Most of the groundwork is already there, under the name "system member":

- `crates/ui/aura-ui/src/events/views/system_members.rs` defines `SystemMember { MergeRunner, Supervisor }` with a name, a fixed two-letter code (`MQ`, `SV`) and a description. `AgentSummary.system` marks a row as one of them.
- `crates/surface/aura-app/src/event_loop/channels/system.rs` (399 lines) builds a MEMBERS row for each channel. The merge-runner row comes from the queue view plus what the cloud runner hook `says`, and `factory/service.rs::publish` calls `set_runner`. The supervisor row is built from the env vars the desktop supervisor (`aura-desktop/src/supervise.rs`) sets on its child.
- The runner itself lives in `factory/runner.rs` and its children: `RunnerHook`, `status::Shown` with a `RunnerState`, the ladder and supervisor that do recycle and hand-back, and `host.rs`, which provides HOST's rows, `stoppable()` and `stop_all()`. HOST shows a MERGE QUEUE RUNNER section (`renderer/host_tab/mod.rs::runner_lines`) and a `stop queue runner` button (`HostAction::StopRunner`, added in `cloud/view.rs`, handled in `cloud/placement.rs`, also reachable as `/cloud stop-runner`).
- In MEMBERS, clicking the merge-runner row opens `DetailView::MergeRunner` (`app/apps/channels/runner_panel.rs`, `renderer/merge_runner/`), which shows RECENT and each run's output. That panel is the runner's log. Clicking the supervisor row does nothing.
- The AGENTS tab (`app/apps/roster.rs`, `renderer/agents/roster.rs`) only lists `AgentDefinitionSummary` rows. `AgentHub::definition_summaries` (`subagents/lists.rs`) builds them and reserves each name's three-letter prefix in the registry (`reserve_prefixes`). The desktop draws the same terminal renderer on its grid. Its router (`router/routing.rs`) sends list commands to every tab and keeps a copy of each in `lists` slots.

So nothing new runs. The work is to rename the concept, make the definitions and instances first-class, and show them in AGENTS.

## The model (phase 1)

In `aura-ui`, rename `system_members.rs` to `programmed.rs` and `SystemMember` to `ProgrammedAgent`. The `AgentSummary.system` field keeps its name so serialized views stay compatible. Drop the fixed `code()`. Add a `preferred_abbreviation()` (`MRU`, `SUP`), used only until the registry has reserved one. Add `no_instance()` text for each agent. New view types:

```rust
pub enum InstanceState { Running, Idle, Stuck, Stopped }
pub enum InstancePlace { Local, Cloud { machine: String } }
pub struct ProgrammedInstance {
    pub agent: ProgrammedAgent,
    pub code: String,            // MRU1, SUP1
    pub key: String,             // the repo's common dir, or "app"
    pub label: String,           // repo name, or "desktop app"
    pub state: InstanceState,
    pub place: InstancePlace,
    pub started_ms: Option<u64>,
    pub title: String,           // what it does now
    pub error: Option<String>,
    pub channels: Vec<String>,   // channels whose MEMBERS list it
    pub stoppable: bool,
    pub recent: Vec<InstanceEvent>, // { at_ms, text }
    pub log: Option<String>,     // where its full log is
}
```

The other `aura-ui` changes:

- `AgentDefinitionSummary` gains `programmed: Option<ProgrammedAgent>` (`serde(default)`).
- Add `UiCommand::SetProgrammedInstances(Vec<ProgrammedInstance>)`.
- Add `UiEvent::Programmed(ProgrammedAction)` with `ProgrammedAction::Stop { code }`. `event.rs` is at 500 lines, so tighten a multi-line doc comment there to stay under the limit.
- `RunnerRow` gains `code` (`serde(default)`).

Fix the struct literals that list every field (desktop `demo/mod.rs`, `shell/snapshot/*`, terminal tests) with `..Default::default()`.

## The app side (phase 1)

New module `crates/surface/aura-app/src/event_loop/programmed/`. It replaces the logic in `channels/system.rs`, which shrinks to a call into it:

- `mod.rs` holds the instance table (a `Mutex`, like the `RUNNERS` static it replaces). It keeps the reserved prefixes, the runner instances by repo key in the order they were first seen, and the supervisor instance. It exposes `all()`, `member_rows(channel_id)` for MEMBERS, `set_runner(..) -> bool` (whether anything changed), `set_prefixes`, `code_of(key)` and `stop(code)`.
- `definitions.rs` has `programmed_summaries(prefixes)`. `AgentHub::definition_summaries` appends the programmed names after the LLM names in `reserve_prefixes`, so their abbreviations come from the same registry and no LLM definition can take them. It then appends their rows and stores the prefixes in the table. A user definition file named `supervisor` or `merge-runner` is left out of the roster with a `warn!`, because the names are reserved.
- `runner.rs` holds the code moved from `system.rs`: `runner_row_at`, `running_title` and `stuck_line`, factored into a pure `runner_status(view, says, now) -> (title, error, busy)`. It adds a pure `runner_state(facts, view, now) -> (InstanceState, InstancePlace)`:
  - **Stuck:** the runner is Unreachable, StartFailed or in the ladder's trouble, or a run has been silent past `STUCK_AFTER`.
  - **Stopped:** the cloud runner was stopped, by the user or by a hand-back. Its title still says merges land on this computer.
  - **Running:** merges are under test, or the runner is Starting or Landing.
  - **Idle:** anything else.
  - **Place:** `Cloud { machine }` while a cloud runner has a machine and isn't Stopped or Fallback, otherwise `Local`. A queue with no hook is always Local.
- `supervisor.rs` builds the supervisor instance from the env, which is the code moved from `system.rs`. The supervisor sets a new `AURA_SUPERVISOR_STARTED_AT` (Unix ms, its own start, kept across respawns) in `supervise.rs::spawn`, and `app_log/watchdog.rs` declares the constant. RECENT comes from the last 10 `app_restart` and `app_gave_up` records, read once from the tail (256 KiB at most) of `AURA_HOME/logs/swarm.jsonl` in `spawn_blocking`. A pure parser does the reading so it can be tested. `log` is the journal's path.
- `tests.rs` covers the registry entries, the state mapping table and the codes.

Codes are the reserved abbreviation plus an ordinal. Runners are numbered `MRU1`, `MRU2` in the order their queues are first published in this run, and a number is never reused within the run. The supervisor is `SUP1`.

**Decision: an instance exists only while something runs.** A desktop app without a supervisor (the terminal app, or `AURA_SUPERVISE=0`) has no supervisor instance. The MEMBERS "Off" row goes away, and the existing test is changed to match. This changes the documented invariant in `system.rs`, and the doc records it.

Wiring:

- `RunnerHook` gets a `key` field. `status::Shown` gets `started_ms` (set in `started()`) and a `facts()` accessor returning the state, machine, start time, trouble and stoppable flag. `runner.rs` is at 479 lines, so `facts()` goes in `status.rs` and `host.rs`.
- `service.rs::publish` (492 lines) makes one call, `programmed::publish_runner(&self.commands, key, label, hook, views)`. That call updates the table, sends `SetProgrammedInstances` when the instances changed, and returns whether MEMBERS changed. All the new logic stays in the new module.
- `session/mod.rs::show_opening` computes `definition_summaries()` first, so prefixes are reserved before any row, and sends `SetProgrammedInstances(all())` after `SetAgentDefinitions`.
- `UiEvent::Programmed(Stop { code })` is handled in `ui_events` and calls `hook.stop()` for that one repo (a new `host::stop(key)`). `/cloud stop-runner` keeps calling `stop_all()`.
- HOST keeps its MERGE QUEUE RUNNER rows, because machine costs belong there. Each row is now named with its instance code (`MRU1 aura-harness`). **Decision:** the `stop queue runner` HOST button is removed (`cloud/view.rs`); Stop now lives on the instance. The QUEUE line in `status.rs` says to stop the runner from its agent in AGENTS or with `/cloud stop-runner`.
- MEMBERS rows take their code from the instance (`MRU1`, `SUP1`, no longer `MQ`, `SV`), and so does the runner panel header (`renderer/merge_runner/mod.rs`).
- The queue's single-owner model is untouched. Instances are read-only views built from the hub's copy of the queue and the hook's status, and Stop goes through the existing `RunnerHook::stop`.

The terminal side of phase 1 is small:

- Store the instances in `App`, handled in `commands/agents.rs`.
- Programmed definitions get no Start, Edit or Delete in `definition_menu_at`.
- `/spawn` and the `/agent` picks skip them.
- The desktop router sends `SetProgrammedInstances` to every tab and keeps it in a new `lists` slot.

Phase 1 ships through the merge queue before phase 2 starts.

## The AGENTS tab (phase 2, on a fresh branch)

AGENTS lists each programmed definition among the others, in roster order. Under it go its instances, one single-line row each (AGENTS stays a single-line list, per the STYLEGUIDE).

```text
@  rust-engineer                               REN
⚙  merge-runner                                MRU
   ●  aura-harness  Landing on aura-queue-8ca3 ☁ MRU1
⚙  supervisor                                  SUP
   ●  desktop app  Watching the app             SUP1
```

- A programmed definition's mark is Carbon's `Icon::Settings`, drawn through `row_icon` in the icon column; a terminal shows its fallback glyph. LLM definitions keep their muted `@`. This is a Decision added to design-system.md's left-panel decisions.
- An instance row sits at depth 1 and reuses the PROJECTS rows' state glyphs and colors: running lit, idle muted, stuck in `error` with the name in `error`, stopped as a hollow muted dot. The name is the label, the detail is the title, a cloud place uses the row's `ItemCloud`, and the end is `RowEnd::Code` with the instance code.
- In `app/apps/roster.rs`, `shown_definitions` becomes `shown_roster_rows() -> Vec<RosterRow>`, where `RosterRow` is `Definition(i)` or `Instance(j)`. Instances show when their definition does. A new `HoverTarget::InstanceRow(j)` handles hover. `definition_row_at` becomes `roster_row_at`, and scroll and wheel count all rows. The keyboard selection stays on definitions. If the roster files pass 500 lines, split them into `roster/`.
- Clicking a programmed definition, or pressing Enter on it, opens its first instance. With no instance, the chat says the agent's `no_instance()` text. Clicking an instance opens it. A runner with a channel opens the existing runner panel for that channel (a new `open_runner_panel_of(channel_id)`), since that panel is its log. Anything else opens a new `DetailView::Instance(code)`.
- The new panel is drawn in `renderer/programmed/` with `Info`, like the runner panel. The header is the agent's name, plus `SUP1 · PROGRAMMED · THIS COMPUTER` or the machine. Then come the description, State, Where, Started (time and how long ago), Now and Error, then RECENT, then LOG with the log path.
- Right-clicking an instance opens `MenuTarget::Instance(code)` with Open, and Stop when it is `stoppable`. Stop sends `UiEvent::Programmed(Stop)`.
- In MEMBERS, the supervisor row now opens its instance panel as well (`channel_member_chat.rs`).
- The desktop gets nothing beyond the shared renderer and a snapshot test.

## Docs and changelog

- Write `docs/programmed-agents.md`. It covers what a programmed agent is, the two that exist, the registry and abbreviations, the instance model and code numbering, the state mapping table, where each one's log is, the controls and single ownership, and a Decisions section: instance only while running, Stop moved off HOST, the gear mark, reserved names, codes not stable across restarts, and no Restart because the app restarts the runner itself and a user-stopped runner starts again with the next app start.
- Point `merge-queue-runner.md`, `running.md` and the STYLEGUIDE's AGENTS line at the new doc.
- Add one changelog entry per phase in `repos/aura-harness/changelog.d/<branch last part>.md`.

## Checks

From `repos/aura-harness`, run the following for each phase before `git_ship`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`
- `cargo test -p aura-ui -p aura-app -p aura-ui-terminal -p aura-desktop`

No dependency changes, so hakari is untouched.

Tests:

- **Phase 1:**
  - aura-ui: an `AgentDefinitionSummary` round trip and a `ProgrammedInstance` serde round trip.
  - aura-app: the programmed summaries come after the LLM ones with registry-reserved abbreviations, and a user file with a reserved name is dropped. Also a table-driven `runner_state` test, code numbering, the supervisor env and journal parser, and the updated MEMBERS row tests in the new module.
  - aura-ui-terminal: the programmed definition menu has no Start, Edit or Delete, and `/spawn supervisor` is refused.
- **Phase 2:**
  - Terminal renderer tests (`renderer/tests/programmed_agents.rs`): rows, glyphs, codes and stuck in red; clicks open the runner panel or the instance panel; the menu Stop sends the event; the HOST row shows the code.
  - The updated `system_members.rs` tests.
  - A desktop snapshot test in a new `shell/snapshot/programmed.rs`, because `panel_lists.rs` is at 442 lines.

## What could go wrong

- Whoever ships first among the files near 500 lines (`event.rs`, `service.rs`, `runner.rs`, `placement.rs`) hits the limit, so the new logic lives in new modules.
- Renaming `SystemMember` touches about ten sites. The serde shape is unchanged because the variant names stay the same.
- Removing the HOST button changes the HOST tests. `/cloud stop-runner` still works, so nothing that scripts it breaks.
