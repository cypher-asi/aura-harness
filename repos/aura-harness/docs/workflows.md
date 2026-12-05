# Workflows

Status: design (phase 1). Nothing here is built yet. The types and the
UI-facing API in [The API the UI uses](#the-api-the-ui-uses) are the
contract FEN6 (canvas editor) and RUS205 (WORKFLOWS app tab) build
against; they land first, as their own PR.

## What a workflow is

A **workflow** is a named, versioned graph. It has exactly one
**ignition node**, the trigger, and one or more **agent nodes**, each an
instance of a permanent agent (`rust-engineer`, `researcher`, ...),
joined by edges. When the ignition fires, a **run** starts: the agent
nodes run in order, each as a real agent through the kernel, each fed
what the nodes before it produced. Every run is kept in the workflow's
history with a structured **run log** of its steps.

## Reuse, extend or replace the node's processes

**Decision: leave processes as they are, reuse their parts, build
workflows beside them.**

`aura-node`'s processes (`aura-store-db/src/processes/`, `/v1/processes`)
are one cron and one prompt for the node's own agent, stored sealed in the
node's VM. They are fired by an external swarm `ProcessCronService`, by
design: their prompt and history must never leave the VM, and only
`(id, cron, enabled, next_run_at)` is exported ("trigger outside, data
inside"). That model does not fit workflows:

- a workflow is a graph of several agents, not one prompt for one agent;
- workflows live in the hub app, where agents are spawned, placed in the
  cloud or locally, and shown; the node has no registry of permanent
  agents, channels or the UI;
- the firing service is not in this repo, so extending processes would
  leave workflows depending on something we can't test or change.

Replacing processes would change existing data and the swarm contract,
which the brief says to ask about first, and nothing needs it. So:

- **Reused:** the cron parsing and validation
  (`processes::schedule::{validate_cron, next_run_after}`, moved to
  `aura-core-workflows` and re-exported from the old path so processes
  keep working), and the sealed per-value store pattern.
- **Untouched:** process records, routes and the trigger registrar.
- **Later, optional:** a process could be shown as a one-node workflow, or
  migrated into one. Not in scope; it changes existing data.

## Crates and layout

New crates follow the existing groups (`core` is pure types, `engine` is
logic with no UI, `store` is persistence, `surface` wires it in):

| Crate / module | Group | What it holds |
|---|---|---|
| `crates/core/aura-core-workflows` | core | Ids, the graph, ignition and node config, validation, cron helpers, templates. Pure, `serde`, no IO, no tokio. |
| `crates/engine/aura-engine-workflows` | engine | The run state machine, the scheduler and catch-up, the event-fold replay, the `NodeRunner`, `Clock` and `RunStore` traits. No hub or UI code. |
| `aura-store-db/src/workflows/` | store | `WorkflowStore`: definitions, versions, runs, run events, scheduler state. |
| `aura-ui/src/events/views/workflows.rs` + `events/workflows.rs` | ui | The views and the nested command/event enums the UI uses. |
| `aura-app/src/event_loop/workflows/` | surface | The `NodeRunner` built on `AgentHub` (spawn, cloud placement, inbox), the event-loop handlers, the timer, the app-event feed, the webhook route. |

`aura-engine-workflows` depends on `aura-core-workflows` only (plus
`tracing`, `thiserror`, `tokio` time for the scheduler). The app depends
on both. Nothing in `core` or `engine` knows about the kernel or the UI,
so the engine is tested with a fake runner and a fake clock, and the app
is tested with real kernel-spawned agents on the mock model.

## Data model

All in `aura-core-workflows`. Ids are newtypes over UUID v4 strings,
validated at the boundary (no `/`, as channel ids):

```rust
pub struct WorkflowId(String);
pub struct NodeId(String);      // unique within a workflow
pub struct EdgeId(String);
pub struct RunId(String);
pub struct WorkflowVersion(u32); // 1, 2, ... bumped by every graph edit

pub struct Workflow {
    pub id: WorkflowId,
    pub name: String,
    pub description: String,
    pub version: WorkflowVersion,
    pub enabled: bool,               // new workflows start disabled
    pub graph: Graph,
    pub project_id: Option<String>,  // where its agents work
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

pub struct Node {
    pub id: NodeId,
    pub label: String,
    pub position: Position,          // canvas only; never affects a run
    pub kind: NodeKind,
}

pub struct Position { pub x: f32, pub y: f32 } // canvas cells, top-left corner;
                                                // whole and non-negative once saved

pub enum NodeKind {
    Ignition(Ignition),
    Agent(AgentNode),
}

pub struct Edge {
    pub id: EdgeId,
    pub from: NodeId,
    pub to: NodeId,
}
```

### Ignition kinds

```rust
pub enum Ignition {
    /// A cron schedule, in `timezone` (IANA name; default the system's).
    Schedule { cron: String, timezone: Option<String>, catch_up: CatchUp },
    /// An HTTP POST to the hub's webhook route (see Triggers).
    Webhook { hook_id: String },   // the secret is stored apart, sealed
    /// An event of the app (see Triggers), optionally filtered.
    AppEvent { event: AppEventKind, filter: EventFilter },
    /// Only "Run now" from the UI.
    Manual,
}

pub enum CatchUp {
    Skip,                      // missed fires are recorded as Missed, not run
    RunOnce { within_ms: u64 },// default: one run for all missed fires,
                               // if the latest is no older than within_ms
}
```

The ignition's **payload** is what the trigger brought: the fire time for
a schedule, the request body (JSON, at most 256 KiB) for a webhook, the
event's fields for an app event, `{}` for a manual run.

### Agent nodes

```rust
pub struct AgentNode {
    pub definition: String,          // permanent agent name, e.g. "rust-engineer"
    pub instructions: Template,      // the prompt, with {{...}} inputs
    pub placement: Placement,        // Cloud (default) | Local
    pub model: Option<String>,       // None: the session's model / Gate
    pub timeout_ms: u64,             // default 30 min, max 6 h
    pub retry: Retry,                // default: no retry
}

pub struct Retry { pub max_attempts: u8, pub backoff_ms: u64 } // 1..=5
```

**Templates** are plain text with `{{name}}` slots and no logic:

- `{{ignition}}`: the ignition payload as compact JSON;
- `{{ignition.<field>}}`: one top-level field of it;
- `{{nodes.<node_id>.output}}`: an upstream node's output;
- `{{previous.output}}`: the output of the node right before this one;
- `{{run.id}}`, `{{run.started_at}}`, `{{workflow.name}}`.

A slot that can't be filled is a validation error when it names a node
that isn't upstream, and an empty string for an absent ignition field.
Rendering is a pure function, so replay renders the same prompt.

### Versioning

Every graph or config edit stores a new version (`w/{id}/v/{version}`)
and bumps `Workflow.version`; renames and enable/disable don't. A run
records the `WorkflowVersion` it started on and always runs that
version's graph, so editing a workflow never changes a run in flight, and
the run log always matches the graph it ran.

## Validation

`Graph::validate(&self) -> Result<ValidGraph, Vec<GraphError>>`, pure,
returning every problem at once so the canvas can mark them all:

- exactly one ignition node, with no incoming edges;
- at least one agent node;
- every edge's `from` and `to` name existing nodes; no duplicate edges or
  self-loops;
- **no cycles** (a topological sort must succeed). Loops are not
  supported; a workflow that must repeat is fired again by its ignition;
- every agent node reachable from the ignition;
- **v1 shape: a sequence.** Each node has at most one outgoing and one
  incoming edge (`GraphError::Branching`). Lifted when fan-out lands;
- every template slot resolvable, every cron valid, every permanent agent
  known (checked by the app, which knows the roster), timeouts and
  retries in range.

Only a valid graph can be enabled or run. An invalid one can be saved, so
the canvas can keep work in progress.

## Execution

### Walking the graph

The engine is a pure state machine over **run events**:

```rust
pub enum RunEvent {
    Started { run_id, workflow: WorkflowId, version, ignition: IgnitionFire, at_ms },
    NodeStarted { node: NodeId, attempt: u8, agent: AgentRef, prompt_hash: String, at_ms },
    NodeFinished { node, attempt, outcome: NodeOutcome, at_ms },
    Cancelled { by: CancelledBy, at_ms },
    Finished { status: RunStatus, at_ms },
}
```

`RunState::apply(&mut self, &RunEvent)` folds an event in;
`RunState::next(&self) -> Vec<Effect>` says what to do now (`StartNode`,
`RetryAt`, `Finish`, ...). The driver performs effects and records what
came of them as new events. A node starts when **all** of its upstream
nodes have finished well. For a sequence that is "the one before it"; for
fan-out later, several nodes become ready at once and start together, and
fan-in is the same rule (a node waits for all its inputs, and its
`{{nodes.<id>.output}}` slots name each). So branching needs only the
validation rule lifted, not a new engine.

### Each node is a real agent

The app's `NodeRunner` starts a node the way the `assign` tool starts a
new channel member:

1. Register an instance of the permanent agent
   (`AgentRegistry::create_instance`) in the workflow's project, with
   `spawned_by: SpawnedBy::Workflow { .. }` (see Provenance).
2. Place it: `Cloud` goes through the same path as a cloud channel member
   (`cloud::member_start`), `Local` opens a session on this machine. A
   cloud node with no cloud set up fails the node with that reason; it
   never silently runs locally.
3. Deliver the rendered prompt as a turn (`deliver_with_images`, with a
   new `SteerSource::Workflow`), so the agent runs through its kernel:
   policy, approvals, tool permissions, the inbox, the factory, records,
   traces and Gate all apply as for any agent. An approval the node waits
   on shows in the UI as usual and counts against the node's timeout.
4. The node's **output** is the agent's final reply of that turn (its
   last assistant message, cut to 64 KiB for templates; the full reply
   stays in the agent's own record). The runner learns it from the turn's
   `WorkDone` (local) or `TurnOutcome` (cloud), the same signals the
   inbox uses for reports.

Agents of a run stay registered after it, listed under the workflow, so
their chats can be opened from the run log, and archived with the
workflow's run history policy (default: archive them when the run ends;
the record stays).

### Failure, retry, cancel, timeouts

- A node **fails** when its turn fails (model error, refused tool chain,
  the agent's own failure), when its machine can't start, or on timeout.
- **Retry:** with `max_attempts > 1`, a failed node is tried again after
  `backoff_ms`, on the **same agent**, with a harness turn saying what
  failed, so it keeps its context. Attempts are separate steps in the
  log.
- A node that fails for good fails the run; nodes after it are `Skipped`.
- **Timeout:** each attempt has `timeout_ms`, enforced by the driver with
  `tokio::time::timeout` around waiting for the turn; on expiry it cancels
  the turn (`hub.cancel` / the cloud stop path) and records `TimedOut`.
- **Cancel** (UI "Cancel" or the workflow being disabled with
  `cancel_running`): cancels the running node's turn, records `Cancelled`,
  skips the rest. Work already done stays done.
- A run whose app quits mid-node is picked up on restart from its events:
  a node whose agent's turn is still running (cloud) is followed again; a
  local node interrupted mid-turn is marked `Interrupted` and retried if
  it has attempts left, else the run fails. A run is never silently
  dropped.

## Provenance

A new field on the agent's registry row, `AgentRecord.spawned_by`,
`#[serde(default)]`, so rows written before it load as `None` (unknown,
treated as the user):

```rust
pub enum SpawnedBy {
    User,
    Agent { parent: AgentId },          // task / spawn
    Channel { channel_id: String },     // assign
    Workflow { workflow_id: WorkflowId, run_id: RunId, node_id: NodeId },
}
```

It is set once, at registration, and never changed. It is shown:

- in the agent's rows (`AgentSummary.spawned_by`, so PROJECTS and the
  archive can badge it) and its chat header;
- in the agent's **record**: the first `UserPrompt` of a workflow node
  carries `provenance` in its prompt payload, so the record itself says
  where the turn came from, and replay sees it.

Existing spawns are tagged from now on (`Agent`, `Channel`); old rows
stay `None`. This touches `aura-engine-registry`'s `row_matches`, which
lists every field and so won't compile until it covers this one.

### What is built (Phase 2, triggers)

- **Schedules:** `aura-engine-workflows::Schedule` (five-field cron, in
  the system's time, UTC or any IANA zone through `chrono-tz`, following
  the zone's wall clock across DST) and the app's
  30 s ticker (`workflows::scheduler`), with the catch-up rule above.
- **Webhooks:** `workflows::webhooks`, on `127.0.0.1:19850` (or the next
  free of `19851..19854`), `POST /hooks/{hook_id}`, bearer secret (hash
  stored under `h/{hook_id}`), 64 KiB, 10 calls a minute per hook, 10 s
  per call.
- **App events:** `workflows::app_events`. All seven fire:
  `ChannelPost` (the user's posts), `TurnEnded` (not for workflow node
  agents), `WorkflowRunEnded` (never for the workflow itself),
  `MergeLanded` / `MergeFailed` (each merge-queue entry that ends, from
  `factory::service`), `PlanWritten` and `TaskFinished` (from the task
  board). Off-loop sources send through one channel
  (`LiveRuns::send_event`, `TaskBoard::set_events`); an event naming an
  agent gets that agent's project for the `project_id` filter.

### What is built (Phase 2, engine)

- `aura-engine-workflows::run_workflow` walks the run against a
  `NodeRunner` and a `RunSink`, tested against fakes on paused time.
- The app's runner registers an instance of the node's permanent agent
  (titled `{workflow} › {node}`), hands it the rendered prompt as a
  harness notice, and takes the agent's final reply from the turn's
  `WorkDone` (`workflows::node_turn_ended`). Cancel or timeout stops the
  agent's turn.
- **Provenance:** each node's agent is registered with
  `spawned_by: SpawnedBy::Workflow { workflow_id, run_id, node_id }` on its
  registry row (`AgentRecord` / `RegisteredAgent`, `#[serde(default)]`, so
  older rows load as `None`), set once by
  `AgentRegistry::create_spawned_instance`, and titled
  `{workflow} › {node}`. Its agent row carries it as
  `AgentSummary.spawned_by` (`SpawnedByView`), and the title names the
  workflow and node in the list. The prompt is the rendered template
  alone; the `<workflow>` marker is gone. Only workflow spawns are tagged
  so far (`User`, `Agent` and `Channel` can follow).
- **Cloud nodes:** a node placed in the cloud (the default) registers its
  agent as a cloud member (`cloud_starts`, `cloud_members`), in the
  workflow's project or the launch project, so its prompt starts it on a
  machine of its own first, as a cloud channel's member is. Its reply
  comes back from the cloud turn's end (`workflows::cloud_turn_ended`,
  from `cloud::handle_ended`); a start that fails fails the node with
  that reason (`workflows::node_failed`, from `fail_cloud_start`). It
  never runs on this computer instead. Cancel and timeout stop the turn
  on its machine.
- Each step's `tool_calls` counts the tool calls in its agent's turn (the
  agent is new for the attempt, so its whole conversation), from the
  turn's messages here or in the cloud; `cost_usd` is what the agent and
  any it spawned cost at list prices (`None` when no call had a price);
  `record_seqs` is the first and last seq of its record, the turn the log
  links to (`AgentHub::record_cost_and_span`, read off the loop).

## Triggers

### Schedule (cron)

- The scheduler lives in the hub's event loop, one task, one timer: it
  sleeps until the earliest `next_fire_at` of the enabled scheduled
  workflows (capped at 60 s, to notice clock jumps), fires what is due,
  and computes the next fire with `next_run_after`.
- **Persistent:** `next_fire_at` and `last_fired_at` are stored per
  workflow (`workflow_sched` rows), written in the same batch as the run's
  `Started` event, so a fire is recorded exactly once even across a crash.
- **Catch-up after downtime:** on start, each workflow whose
  `next_fire_at` passed while the app was closed follows its `CatchUp`:
  - `RunOnce { within_ms }` (**default, 1 hour**): one run, payload
    `{"missed": n, "scheduled_at": ...}`, if the latest missed fire is
    within the window; otherwise the misses are recorded as `Missed` runs
    and nothing runs;
  - `Skip`: misses recorded as `Missed`, nothing runs.
  Never "run all": a laptop closed for a week must not start 168 hourly
  runs.
- Times are UTC internally; `timezone` only shapes the cron.

### Webhook

- **Where:** the hub's existing local API server (`aura-app` `api_server`,
  bound to `127.0.0.1`), route `POST /v1/workflows/hooks/{hook_id}`.
- **Auth:** each webhook has its own 256-bit secret, generated at creation,
  shown once in the UI and stored sealed. A request must carry
  `Authorization: Bearer <secret>` or an `X-Aura-Signature:
  sha256=<hex HMAC of the body>`; compared in constant time. 401 on a
  wrong or missing one, 404 for an unknown or disabled hook, 413 over
  256 KiB, 429 past 10 fires a minute per hook. The body is the payload.
- **Reach:** localhost only, so scripts and tools on this machine can fire
  it. **Not exposed to the internet** in v1 (see Decisions).

### App events

Events that exist today and can be subscribed to, published by the event
loop into one bounded `tokio::sync::broadcast` the workflow engine reads:

| `AppEventKind` | Fired when | Filter fields |
|---|---|---|
| `ChannelPost` | a post is added to a channel | `channel_id`, author kind |
| `MergeQueueMerged` / `MergeQueueFailed` | the merge queue lands or bounces an entry | repo, branch |
| `AgentTurnEnded` | an agent's turn ends | agent definition, ok/failed |
| `PlanWritten` | `create_plan` writes a plan | project |
| `TaskFinished` | a factory task finishes | project |
| `WorkflowRunFinished` | another workflow's run ends | `workflow_id`, status |

A run started by an event of a run of its own workflow is refused
(`AppEvent` loop guard), so workflows can't fire themselves forever.
`HookEvent` (plugin lifecycle) is per-turn and too fine to trigger on; it
is not offered.

### What can fire while the app is closed

**Nothing.** The hub is the scheduler, the webhook server and the event
source, and none of them run while the app is closed. Cloud nodes of a run
that started before the app closed keep running on their machines and are
picked up when it opens; no new run starts. Missed schedules are handled
by `CatchUp` on the next start. Firing while closed needs a scheduler in
the cloud: see Decisions.

## Persistence

New column families in the shared agent-state RocksDB, all **sealed**,
added to `EXPECTED_COLUMN_FAMILIES`, `ALL_CFS` and `SEALED_VALUE_CFS`:

| CF | Keys | Value |
|---|---|---|
| `workflows` | `w/{id}` current; `v/{id}/{version:010}` each version; `t/{id}` its schedule state; `h/{hook_id}` the webhook secret and its workflow | `Workflow`, `Workflow`, `ScheduleState`, `WebhookSecret` |
| `workflow_runs` | `r/{workflow_id}/{started_ms:020}/{run_id}`; `i/{run_id}` that key | `RunSummary` (status, version, times, cost) |
| `workflow_run_events` | `{run_id}/{seq:010}` | `RunEvent` |

(Built: `aura_store_db::workflows::WorkflowStore`. The schedule state
sits in `workflows` under `t/`, so there are three column families, not
four.)

- Every state change is one `WriteBatch`: an event, the run summary it
  updates and, for a fire, the scheduler row. All of it lands or none does.
- **Replay:** a run's state is `fold(RunState::default(), events)`, so
  loading a run is replaying its events, and replay yields the same state
  every time (tested).
- **Kernel txs where agent state changes:** a workflow writes no agent
  state itself. Each node's agent records its own work in its own kernel
  record as any agent does, and its prompt tx carries the provenance. The
  run events reference agents and their record seqs; they never duplicate
  the agent's transcript.
- History: the newest 200 runs per workflow are kept; older run summaries
  and events are pruned in the batch that starts a new run.

## Run log

`RunLog` is built from a run's events plus each node agent's record
(read-only), one `RunStep` per node attempt:

```rust
pub struct RunStep {
    pub node: NodeId,
    pub label: String,
    pub attempt: u8,
    pub agent: Option<AgentRef>,     // id + code (e.g. REN12), to open its chat
    pub started_at_ms: Option<u64>,
    pub ended_at_ms: Option<u64>,
    pub status: StepStatus,          // Pending | Running | Succeeded | Failed
                                     // | TimedOut | Cancelled | Skipped | Interrupted
    pub input_summary: String,       // the rendered prompt, cut to 2 KiB
    pub output_summary: String,      // the output, cut to 2 KiB
    pub error: Option<String>,
    pub tool_calls: u32,             // from the agent's record of that turn
    pub cost_usd: Option<f64>,       // from its call usage, as the footer shows
    pub record_seqs: Option<(u64, u64)>, // its turn in the agent's record
}
```

Full inputs and outputs stay in the agent's record; the log links to it.

## The API the UI uses

`command.rs` and `event.rs` are at the 500-line limit, so workflows get
one nested variant each and their own modules
(`aura-ui/src/events/views/workflow_api.rs`). The WORKFLOWS tab's
interim interface (`UiEvent::Workflow { id, action }`, `SetWorkflows`,
`views/workflows.rs`, served by `aura-app`'s in-memory `workflows`)
stays until runs land, then the tab moves to this API and it goes:

```rust
// UI -> session
UiEvent::WorkflowRequest(WorkflowRequest)
pub enum WorkflowRequest {
    List,
    Open(WorkflowId),                       // asks for SetWorkflow
    Create { name: String },                // a new disabled workflow with
                                            // one Manual ignition; Created, SetList
    Duplicate(WorkflowId),                  // a disabled copy of the latest version;
                                            // Created, SetList
    SaveGraph { id: WorkflowId, base_version: WorkflowVersion, graph: Graph },
    Rename { id: WorkflowId, name: String, description: Option<String> }, // None keeps it
    SetEnabled { id: WorkflowId, enabled: bool },
    Delete(WorkflowId),                     // keeps its run history
    RunNow { id: WorkflowId, payload: Option<serde_json::Value> },
    CancelRun(RunId),
    History { id: WorkflowId, before: Option<u64>, limit: u16 },
    RunLog(RunId),
    RotateWebhookSecret { id: WorkflowId }, // answers with WebhookSecret once
}

// session -> UI
UiCommand::WorkflowUpdate(WorkflowUpdate)
pub enum WorkflowUpdate {
    SetList(Vec<WorkflowSummary>),
    Created { id: WorkflowId },             // after Create or Duplicate, before SetList
    ActionFailed { id: Option<WorkflowId>, message: String }, // any refused request
    SetWorkflow(WorkflowDetail),            // graph + validation problems
    Saved { id: WorkflowId, version: WorkflowVersion },
    SaveRejected { id: WorkflowId, reason: SaveRejection, current: WorkflowVersion },
                                            // stale base: followed by SetWorkflow
                                            // of the stored graph
    SetHistory { id: WorkflowId, runs: Vec<RunSummary> },
    RunChanged(RunSummary),                 // live, for open lists
    SetRunLog(RunLog),
    StepChanged { run_id: RunId, step: RunStep }, // live
    WebhookSecret { id: WorkflowId, url: String, secret: String },
}

pub struct WorkflowSummary {
    pub id: WorkflowId, pub name: String, pub enabled: bool,
    pub description: String,
    pub ignition: IgnitionSummary,          // { kind: IgnitionKind, label: String }
    pub nodes: usize, pub last_run: Option<RunSummary>,
    pub next_fire_at_ms: Option<u64>,
}

pub struct WorkflowDetail {
    pub workflow: Workflow,
    pub problems: Vec<GraphProblem>,        // { target: Node | Edge | Workflow,
                                            //   field: Option<String>, message, error }
    pub definitions: Vec<String>,           // permanent agents a node can use
}

pub struct RunSummary {
    pub run_id: RunId, pub workflow_id: WorkflowId, pub version: WorkflowVersion,
    pub fired_by: IgnitionFireKind,         // Schedule | Webhook | Event | Manual | CatchUp
    pub status: RunStatus,                  // Running | Succeeded | Failed | Cancelled | Missed
    pub started_at_ms: u64, pub ended_at_ms: Option<u64>,
    pub cost_usd: Option<f64>,
}
```

- `IgnitionKind` is `Schedule | Webhook | AppEvent | Manual`; the label is
  short text such as "Every day at 09:00". `RunNow` is answered by
  `RunChanged` once the run starts, or `ActionFailed` (say, the graph is
  invalid). Every request that is refused is answered by `ActionFailed`.
- `SaveGraph` is optimistic: `base_version` must match the stored version,
  or it is rejected, so two editors can't silently overwrite each other.
  A rejection carries the current version and is followed by a
  `SetWorkflow` of the stored graph, so the editor can reload and re-apply.
- The canvas mints the ids of the nodes and edges it adds: a node is
  named after its permanent agent (`reviewer`, then `reviewer-2`), an
  edge `e1`, `e2`, … ; validation refuses duplicates.
- v1 graphs are a single chain from the ignition: at most one edge into
  and one out of each node. The canvas refuses a second one before it
  saves.
- On the canvas a node shows its latest `RunStep.status` as a kit icon
  and a word: Running → `InProgress`, Succeeded → `Succeeded`, Failed /
  TimedOut / Interrupted → `Failed`, Pending → `Pending`, Cancelled /
  Skipped → `Idle`.
- Every type is `serde` with `#[serde(rename_all = "snake_case")]`, so
  the desktop front end and a later HTTP API use the same shapes.
- The canvas owns `Position`s and sends them in `SaveGraph`; moving a node
  bumps the version like any edit (cheap, and keeps versions exact).

## Editing and running on the canvas

The canvas (`aura-ui-terminal` `canvas/` and `app/workflow/`, drawn by
the desktop in `aura-desktop` `canvas/workflow/`) edits the graph like a
node editor; every edit is saved with `SaveGraph` as it is made.

- **Pins.** A node has an out-pin on its right border and, but for the
  ignition, an in-pin on its left. Dragging from an out-pin draws a wire
  that follows the pointer and snaps to an in-pin it may end on; letting
  go there makes the edge. A drop anywhere else, onto the same node,
  into the ignition, onto an edge already there or one closing a loop
  does nothing.
- **Right-click menus.** On the empty canvas, "Add agent" lists the
  permanent agents a node can be (`WorkflowDetail::definitions`, else
  the app's own, programmed agents left out) and puts the one picked at
  the cell clicked, running in the cloud. On a node: Edit (its settings
  in the right column), Duplicate (an agent node, below it, unjoined),
  Disconnect (every edge in or out) and Delete (not the ignition). On a
  wire: Delete. Delete and Backspace still remove what is selected.
- **Run.** The bar on the canvas's top row has Run, which sends
  `RunNow`: it says "Starting…" until `RunChanged` brings the run, then
  "Running" with a Stop button that sends `CancelRun`, then how the run
  ended (Succeeded, Failed or Cancelled). The nodes show their step's
  status live as `StepChanged` arrives. A run the core refuses
  (`ActionFailed`, such as a graph that can't run yet) says "Failed",
  with the core's reason on the canvas.

## Defaults chosen (safe)

- New workflows start **disabled**; enabling is the opt-in to scheduled,
  webhook and event runs.
- Catch-up `RunOnce` within **1 hour**; older misses recorded, not run.
- Webhooks **localhost only**, per-hook secret, rate-limited.
- Nothing runs while the app is closed.
- Agent nodes: placement **cloud** (as the spec says), timeout **30 min**,
  **no retry**, the session's model.
- Loops not supported; fan-out/fan-in later.
- Processes untouched.

## Decisions needed

1. **Running in the cloud while the app is closed.** Needs a scheduler in
   the cloud (a small always-on service or the node gateway firing hub-side
   workflows), and it runs agents and spends money while the user is away.
   Proposed: not in v1; ask again with a design if wanted.
2. **Webhooks from the internet.** Needs a public endpoint (the node
   gateway or a cloud relay forwarding to the hub). Proposed: not in v1;
   localhost only.
3. **Catch-up default.** Proposed `RunOnce` within 1 hour, which can start
   a run right after the app opens. The alternative is `Skip` by default.

## Phases and PRs

1. `aura-core-workflows` types, validation, templates, cron helpers, and
   the UI API types (this document's contract), with serde round-trip and
   validation tests. Then FEN6 and RUS205 are told the merge commit.
2. `WorkflowStore` and the new column families; replay.
3. `aura-engine-workflows`: the run state machine, retry, cancel, timeouts,
   the scheduler and catch-up, against fakes.
4. App wiring: `NodeRunner` on `AgentHub`, provenance, the handlers, the
   two-node mock-model test through real kernels.
5. Triggers: webhook route with auth, app events.
