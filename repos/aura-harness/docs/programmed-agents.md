# Programmed agents

Most permanent agents are LLM agents: a Markdown file with a model, a
prompt and skills (`docs/agents.md`). A **programmed agent** is a
permanent agent whose behavior is code. It has no model, prompt, plan
limit or file to edit, and only the app starts its instances. It sits in
the same roster as the LLM agents, so the fleet shows in one place.

There are two, defined once in `aura-ui`
(`crates/ui/aura-ui/src/events/views/programmed.rs`, `ProgrammedAgent`):

| Agent | What it does | Instances |
|---|---|---|
| `merge-runner` | Tests and lands a repo's merges, on its cloud runner (a boxd machine such as `aura-queue-8ca31cee`) or on this computer, and recycles or hands back a runner that lands nothing (`docs/merge-queue-runner.md`) | One per repo whose merge queue the app has open |
| `supervisor` | Starts the desktop app again after a crash, or after a freeze of 5 minutes, and ends a quit that hangs (`aura-desktop/src/supervise/`, `docs/app-supervisor.md`) | One when a supervisor started this run of the app |

## The roster

`AgentHub::definition_summaries` (`aura-app/src/event_loop/subagents/lists.rs`)
lists the LLM definitions, then the programmed ones
(`event_loop/programmed/definitions.rs`). Their rows carry
`AgentDefinitionSummary::programmed`, which the UIs use to leave out
Start, Edit and Delete, `/spawn` and the `/agent` picks.

Their abbreviations come from the same registry as every other
definition's: their names are passed to `reserve_prefixes` after the LLM
names, so they get `MRU` and `SUP` unless something holds those letters
already, and no LLM definition can take them later. Until the registry
answers, `ProgrammedAgent::preferred_abbreviation` stands in.

The names `merge-runner` and `supervisor` are reserved: a user's
definition file with either name is left out of the roster, with a
warning in the log.

## Instances

`event_loop/programmed/mod.rs` keeps the running instances in one table.
Each is a `ProgrammedInstance`:

| Field | Merge runner | Supervisor |
|---|---|---|
| `code` | `MRU1`, `MRU2`, ... | `SUP1` |
| `key` | the repo's common dir | `app` |
| `label` | the repo's folder name | `desktop app` |
| `state` | see below | `running`, `stuck` (stale) or `stopped` (dead): see below |
| `place` | `cloud { machine }` or `local` | `local` |
| `started_ms` | when its machine came up, else when its queue was first published | when the supervisor started (`AURA_SUPERVISOR_STARTED_AT`) |
| `title`, `error` | what its AGENTS row says: the merge under test, a hold, what waits, where merges land, why they wait; nothing while its cloud runner is only up or starting (`Ready on ...`, `Starting its cloud runner` stay in MEMBERS) | nothing while it watches (`Watching the app`, with its restarts, stays in MEMBERS); `Stale: ...` or `Dead: ...` with what to do |
| `channels` | the channels on its repo | none (every channel lists it) |
| `stoppable` | while its cloud runner runs, or the app stopped it | never |
| `recent` | its last 10 changes of state | its last 10 records in its own journal, read across its rotations: restarts, apps it ended, giving up, its start and end |
| `log` | the swarm journal (its `queue_runner*` records); each run's output is in its panel | `AURA_HOME/logs/supervisor.jsonl` |

The session sends them with `UiCommand::SetProgrammedInstances` at start,
whenever the roster is sent, and whenever a runner's instance changes
(`programmed::publish_runner`, from the queue service's `publish`). The
desktop router hands the list to every tab and keeps it for tabs opened
later.

### Codes

A code is the definition's abbreviation and a number. Runners are
numbered from 1 in the order their queues are first published in this
run of the app, and a number is not given twice in a run. The supervisor
is always 1. Codes are not kept across restarts.

### Supervisor states

The supervisor's instance says whether it really still watches, not only
that one started this run. `programmed::watch` looks every 10 seconds,
off the runtime's threads (`programmed/supervisor.rs`, `liveness`):

| State | Title | When |
|---|---|---|
| `running` | `Watching the app` (MEMBERS only; AGENTS' row shows the dot alone) | this app's parent is still the supervisor, and its status file (`supervisor.json`, written every 5 s) changed in the last 30 s |
| `stuck` | `Stale: last checked on the app N min ago` | its status stopped changing, or there is none: it may be stopped or stuck, and a crash may not be restarted |
| `stopped` | `Dead: the supervisor (pid N) ended; this app is not watched` | this app's parent is no longer the supervisor (it was given to init): certain, as an orphan is always re-parented |

A change sends AGENTS the instances and every channel's MEMBERS rows.

### Merge runner states

`programmed::runner::runner_state` maps the runner hook's state and the
queue's view to an instance state:

| State | When |
|---|---|
| `stopped` | the cloud runner was stopped, by the user or by the app's hand-back (merges land on this computer) |
| `stuck` | the runner can't be reached or can't start, the app's supervision found it in trouble, or a run has been silent past 10 minutes |
| `running` | merges are under test, or the runner is starting or landing |
| `idle` | anything else: idle, asleep, or fallen back to this computer |

It runs on its cloud machine while it has one and isn't stopped or fallen
back; a queue without a cloud runner runs on this computer.

## Where they show

- **AGENTS**: each programmed definition among the others, marked with
  the settings icon, and under it its instances, one row each with its
  state's dot, label, title (a cloud one's after the cloud mark) and
  code. A click opens the instance: a merge runner with a channel opens
  its runner panel (its runs' output, the log a member's chat would be),
  anything else a panel with its state, place, start, title, error,
  RECENT and log path. A click on the definition opens its first
  instance, or says how one starts. Right-click an instance for Open,
  and Stop while it may be stopped.
- **MEMBERS**: each channel lists, after its agents, its repo's merge
  runner and the supervisor, coded as their instances (`MRU1`, `SUP1`).
  A runner on its cloud machine has the cloud in the cloud column, as a
  cloud agent does, lit while merges run. The runner's row opens its
  runner panel, the supervisor's its panel.
- **HOST**: the MERGE QUEUE RUNNER rows stay, for the machine and its
  costs, each named by its instance's code (`MRU1 aura-harness`).

## Controls and single ownership

The instances are read-only views: built from the hub's copy of the queue
and its runner hook's status, never stored. The runner still owns the
queue, and the app only reads it. **Stop** on a merge runner's instance
sends `UiEvent::Programmed(Stop { code })`, which stops that repo's cloud
runner through `RunnerHook::stop`, the path the HOST button used: the
runner releases the lease, hands its queue back and its machine
hibernates. `/cloud stop-runner` still stops every repo's runner.

## Decisions

These are the choices made; each can be changed.

- **An instance exists only while something runs.** Without a supervisor
  (the terminal app, or `AURA_SUPERVISE=0`) there is no supervisor
  instance, and MEMBERS no longer shows an "Off" supervisor row.
- **Stop moved off HOST.** The HOST `stop queue runner` button is gone;
  Stop lives on the runner's instance. HOST keeps the runner rows because
  machine costs belong there.
- **No Restart.** The app already restarts a runner in trouble itself
  (recycle, then hand back and try again an hour later), and a runner the
  user stopped starts again with the next start of the app.
- **The gear mark.** A programmed definition's row in AGENTS shows
  Carbon's settings icon where an LLM definition shows its `@`.
- **Reserved names.** A user definition named `merge-runner` or
  `supervisor` is left out of the roster, with a warning.
- **Codes are per run.** Runners are numbered as their queues open in each
  run; a code is not stable across restarts.
- **The runner's log is the swarm journal.** Its records are in
  `AURA_HOME/logs/swarm.jsonl`, and a runner's run output is in its panel
  (served by its node). The supervisor's records go there too, and to a
  small journal of its own, `logs/supervisor.jsonl` (256 KiB, two rotated
  files kept), so its RECENT survives a busy swarm journal rolling over.
  Records written before that journal existed are only in the swarm
  journal: they are not copied over.
- **A supervisor is never shown running when it isn't.** Its instance is
  `stopped` when its process is gone and `stuck` when it stops writing its
  status, both told apart by this app alone (`docs/app-supervisor.md`).
