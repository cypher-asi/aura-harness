# Programmed agents

Most permanent agents are LLM agents: a Markdown file with a model, a
prompt and skills (`docs/agents.md`). A **programmed agent** is a
permanent agent whose behavior is code. It has no model, prompt, plan
limit or file to edit, and only the app starts its instances. It sits in
the same roster as the LLM agents, so the fleet shows in one place.

There are three, defined once in `aura-ui`
(`crates/ui/aura-ui/src/events/views/programmed.rs`, `ProgrammedAgent`):

| Agent | What it does | Instances |
|---|---|---|
| `merge-leader` | Takes in a repo's pushes and is the only one that lands on its target: every merge itself, or, with merge lanes, the lanes' tips. Runs on its cloud runner (a boxd machine such as `aura-queue-8ca31cee`) or on this computer; the app recycles or hands back one that lands nothing (`docs/merge-queue-runner.md`) | One per repo whose merge queue the app has open |
| `merge-runner` | Tests and lands one merge lane's pushes on the lane's branch, `aura-lane/<name>` (`docs/merge-queue-runner.md` §7, Lanes) | One per lane its leader's queue names; none while a repo has no lanes |
| `supervisor` | Starts the desktop app again after a crash, or after a freeze of 5 minutes (`aura-desktop/src/supervise.rs`) | One when a supervisor started this run of the app |

## The roster

`AgentHub::definition_summaries` (`aura-app/src/event_loop/subagents/lists.rs`)
lists the LLM definitions, then the programmed ones
(`event_loop/programmed/definitions.rs`). Their rows carry
`AgentDefinitionSummary::programmed`, which the UIs use to leave out
Start, Edit and Delete, `/spawn` and the `/agent` picks.

Their abbreviations come from the same registry as every other
definition's: their names are passed to `reserve_prefixes` after the LLM
names, so they get `MLE`, `MRU` and `SUP` unless something holds those
letters already, and no LLM definition can take them later. Until the
registry answers, `ProgrammedAgent::preferred_abbreviation` stands in.

The names `merge-leader`, `merge-runner` and `supervisor` are reserved: a
user's definition file with one of them is left out of the roster, with
a warning in the log.

## Instances

`event_loop/programmed/mod.rs` keeps the running instances in one table.
Each is a `ProgrammedInstance`:

| Field | Merge leader | Supervisor |
|---|---|---|
| `code` | `MLE1`, `MLE2`, ... | `SUP1` |
| `key` | the repo's common dir | `app` |
| `label` | the repo's folder name | `desktop app` |
| `state` | see below | `running` |
| `place` | `cloud { machine }` or `local` | `local` |
| `started_ms` | when its machine came up, else when its queue was first published | when the supervisor started (`AURA_SUPERVISOR_STARTED_AT`) |
| `title`, `error` | what its MEMBERS row says: the merge under test, where merges land, why they wait | `Watching the app`, with its restarts |
| `channels` | the channels on its repo | none (every channel lists it) |
| `stoppable` | while its cloud runner runs, or the app stopped it | never |
| `recent` | its last 10 changes of state | its last 10 `app_restart` and `app_gave_up` records |
| `log` | the swarm journal (its `queue_runner*` records); each run's output is in its panel | the swarm journal |

A merge runner (`programmed/lanes.rs`) is built from its leader's queue:
one per lane that an entry names (`MergeEntryView::lane`) or whose tip
waits on the target. Its code is `MRU1`, `MRU2`, ... in the order lanes
are first seen; its key the leader's with `#lane:<name>`; its place and
channels its leader's, since it runs on the leader's machine; its title
the lane's merge under test, how many wait, or its tip waiting on the
target. It is `running` while one of its lane's merges is under test,
else `idle`, and it can't be stopped on its own: Stop on its leader stops
every lane with it.

The session sends them with `UiCommand::SetProgrammedInstances` at start,
whenever the roster is sent, and whenever a runner's instance changes
(`programmed::publish_runner`, from the queue service's `publish`). The
desktop router hands the list to every tab and keeps it for tabs opened
later.

### Codes

A code is the definition's abbreviation and a number. Leaders are
numbered from 1 in the order their queues are first published in this
run of the app, merge runners in the order their lanes are first seen,
and a number is not given twice in a run. The supervisor is always 1.
Codes are not kept across restarts.

### Merge leader states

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
  code. A click opens the instance: a merge leader with a channel opens
  its runner panel (its runs' output, the log a member's chat would be),
  anything else (a merge runner too) a panel with its state, place,
  start, title, error, RECENT and log path. A click on the definition
  opens its first instance, or says how one starts. Right-click an
  instance for Open, and Stop while it may be stopped.
- **MEMBERS**: each channel lists, after its agents, its repo's merge
  leader and the supervisor, coded as their instances (`MLE1`, `SUP1`).
  The leader's row opens its runner panel, the supervisor's its panel.
- **HOST**: the MERGE LEADER rows stay, for the machine and its costs,
  each named by its instance's code (`MLE1 aura-harness`).

## Controls and single ownership

The instances are read-only views: built from the hub's copy of the queue
and its runner hook's status, never stored. The runner still owns the
queue, and the app only reads it. **Stop** on a merge leader's instance
sends `UiEvent::Programmed(Stop { code })`, which stops that repo's cloud
runner through `RunnerHook::stop`, the path the HOST button used: the
runner releases its leases, its lanes' with it, hands its queue back and
its machine hibernates. `/cloud stop-runner` still stops every repo's
runner.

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
- **Reserved names.** A user definition named `merge-leader`,
  `merge-runner` or `supervisor` is left out of the roster, with a
  warning.
- **Codes are per run.** Leaders are numbered as their queues open in each
  run, merge runners as their lanes are seen; a code is not stable across
  restarts.
- **Two merge agents.** The leader is the runner that was `merge-runner`
  (`MRU1`) before merge lanes: the same machine, lease and behavior under
  a new name and code. `merge-runner` now names a lane's agent, which has
  no instance until a repo has lanes.
- **The logs are the swarm journal.** Neither program has a log of its
  own: their records are in `AURA_HOME/logs/swarm.jsonl`, and a runner's
  run output is in its panel (served by its node).
