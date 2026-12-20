# HTTP / WebSocket API

The wire API is Aura's external contract: clients such as `aura-os` talk to the `aura-node` server over HTTP and WebSocket, never by linking workspace crates.

All routes are defined in [`gateway/middleware/`](../crates/surface/aura-node/src/gateway/middleware/) (`create_router`), with handlers grouped under [`gateway/handlers/`](../crates/surface/aura-node/src/gateway/handlers). The shared `RouterState` lives in [`gateway/state.rs`](../crates/surface/aura-node/src/gateway/state.rs). Paths below use Axum path-parameter syntax. Authentication is described in [configuration.md](configuration.md#authentication).

## Runs

A run is the entry point for all work. Start a chat session, dev-loop automaton, or single-task automaton by posting an [`aura_core_protocol::RuntimeRequest`](../crates/core/aura-core-protocol/src/runtime_request/) to `/v1/run`. The [`RuntimeRunResponse`](../crates/core/aura-core-protocol/src/runtime_request/) carries a `run_id` and the WebSocket path the client opens to receive events (and, on chat runs, to send user messages).

`RuntimeRequest.mode` (`agent` / `plan` / `ask` / `debug`, optional) sets the session mode. When omitted it falls back to `AURA_DEFAULT_MODE`, then `agent`. Dev-loop and task-run requests are rejected with `400` unless the resolved mode is `agent`.

| Method | Path | Purpose |
|--------|------|---------|
| POST | `/v1/run` | Start a run (chat / dev-loop / task-run). Body is `RuntimeRequest`; returns `RuntimeRunResponse { run_id, event_stream_url }`. |
| GET  | `/v1/run/list` | List active runs. |
| GET  | `/v1/run/:run_id/status` | Status for one run. |
| POST | `/v1/run/:run_id/pause` | Pause a run. |
| POST | `/v1/run/:run_id/stop` | Stop a run. |

## WebSocket

| Path | Purpose |
|------|---------|
| `/stream/:run_id` | Per-run event stream. Bidirectional on `Chat` runs (user messages in; deltas, tool calls and approvals out); event-only on `DevLoop` / `TaskRun` runs. The `run_id` is the value returned by `POST /v1/run`. A chat run whose request names `model.title_model` titles the chat from its next turn's prompt through that turn's kernel, and sends `chat_title` (`{"type":"chat_title","title":"..."}`) before the turn's `assistant_message_end`, only when the model gave a title. Each model call of a turn ends with `iteration_complete` (`{"type":"iteration_complete","iteration":0,"input_tokens":...,"output_tokens":...}`), after the text it wrote and the tool calls it made, so text after it is the next call's, a reply of its own. While a turn runs, a `user_message` is refused with `turn_in_progress`; `turn_input` (`{"type":"turn_input","content":"..."}`) gives the turn more to read instead. Its agent loop takes the text before its next model call, and the text is recorded as a prompt before the turn's reply. With `"stop_commands":true` (a message of the user; it defaults to `false`) the text is urgent: the node stops the turn's model call under way (keeping the blocks it finished) and cuts short the foreground commands the turn's tool calls run, each returning what it printed with an `[INTERRUPTED]` note, so the model reads the text at once instead of after its call or, say, a long silent `sleep`. With no turn running, `turn_input` is dropped and starts none. A socket attached to a chat run replays what the run sent before, then goes live; with `?mark_replay=true` a `progress` frame of stage `replayed` comes between the two, so a client can tell what is replayed from what is live. |
| `/ws/terminal` | Terminal bridge used by the TUI. |
| `/ws/preview/tcp/:port` | WebSocket-to-TCP bridge for previewing a port served from the workspace. |

TypeScript bindings for the wire types are generated into [`crates/core/aura-core-protocol/bindings/`](../crates/core/aura-core-protocol/bindings).

## Health and workspace

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/health` | Liveness probe, without a token. Also says which build the node runs and when it started: `git_sha` (the commit its binary was built from, or `null`), `build` (its executable's digest on a cloud node, or `null`), `started_at`, `uptime_secs` and `machine_booted_at` (RFC 3339 UTC, or `null`); see `merge-queue-runner.md` §3, "Reading a runner from outside". |
| GET | `/api/files` | List files in the workspace root: `AURA_PROJECT_BASE`, else `AURA_WORKSPACE` (a cloud machine's project directory), else the workspaces directory. |
| GET | `/api/read-file` | Read a file from the workspace root. |
| PUT | `/api/write-file` | Write a file under the workspace root. |
| GET | `/workspace/resolve` | Resolve a project/workspace slug to a filesystem path. |
| POST | `/workspace/import` | Create a workspace from a JSON list of files (12 MiB body limit). |
| DELETE | `/workspace/:workspace_key` | Delete a workspace. |

### Safe workspaces

Per-session Git worktrees with recoverable checkpoints, managed beside the runtime so the caller never touches the host filesystem.

| Method | Path | Purpose |
|--------|------|---------|
| GET, POST | `/workspace/:workspace_key/safe/:session_id` | Status of / prepare the session's worktree. |
| GET | `/workspace/:workspace_key/safe/:session_id/checkpoints/:checkpoint_id/diff` | Diff for a checkpoint. |
| POST | `/workspace/:workspace_key/safe/:session_id/checkpoints/:checkpoint_id/restore` | Restore a checkpoint. |
| POST | `/workspace/:workspace_key/safe/:session_id/apply` | Apply the worktree's changes to the source project. |

## Transactions and records

| Method | Path | Purpose |
|--------|------|---------|
| POST | `/tx` | Submit a transaction for an agent. |
| GET  | `/tx/status/:agent_id/:tx_id` | Status of a submitted transaction. |
| GET  | `/agents/:agent_id/head` | Latest record sequence for an agent. |
| GET  | `/agents/:agent_id/record` | Paginated record scan. |
| GET  | `/agents/:agent_id/tool_calls/:tool_use_id/audit` | The proposal → policy decision → execution chain for one tool call (`{ proposal, policy_decision, decision, execution }`). `decision` is the decoded `PolicyDecision` (verdict, `decided_by` rule, gate `trace`, live `approval`, `mode`, `policy_hash`); `execution` is `null` for denied or pending calls. 404 if no decision is recorded within the last 10,000 entries. |

`POST /tx` accepts only `user_prompt`, `agent_msg`, `trigger`, `action_result`, and `system`. A `user_prompt` payload must be UTF-8 text; it is recorded as a prompt payload with that text, unclassified. Tool proposals, `policy_decision`, and `tool_execution` entries are written by the kernel itself, and `outcome` entries by the terminal and `aura -p`.

During a chat run, the session WebSocket also emits a `tool_policy_decision` frame as soon as each decision is persisted (before the tool runs). It carries the same decision fields plus `seq`, `tx_hash`, and `proposal_tx_hash`.

## Tool permissions and defaults

Tri-state (`on` / `off` / `ask`) tool configuration consumed by the policy gate ([invariants §4](invariants.md#4-full-policy-enforcement)). PUTs append a kernel-built record entry, serialized through the per-agent scheduler claim (§12.a).

| Method | Path | Purpose |
|--------|------|---------|
| GET, PUT | `/users/:user_id/tool-defaults` | Read / write the user's `UserToolDefaults` baseline. |
| GET, PUT | `/agents/:agent_id/tool-permissions` | Read / write per-agent `AgentToolPermissions` overrides. |
| GET | `/agents/:agent_id/tools` | Resolved tool list for an agent (catalog ∩ permissions). |

## Memory

Canonical routes are mounted under `/memory/...`; compatibility aliases are mounted under `/api/agents/:agent_id/memory/...` (the `aura-os` proxy uses the alias form). Both cover:

- Facts: list / create / update / delete, fetch by key.
- Events: list / create / delete, bulk-delete.
- Procedures: list / create / update / delete.
- `GET /memory/:agent_id/snapshot` — full memory snapshot.
- `POST /memory/:agent_id/wipe` — clear all memory for an agent.
- `GET /memory/:agent_id/stats` — counts and token budgets.
- `GET, PUT /memory/:agent_id/continuity` — read / update the continuity config.
- `GET /memory/:agent_id/retrieval/latest` — the latest retrieval trace.
- `POST /memory/:agent_id/consolidate` — trigger consolidation.

The alias router also exposes `GET /api/agents/:agent_id/memory` (snapshot) and `DELETE /api/agents/:agent_id/memory` (wipe).

## Skills

| Method | Path | Purpose |
|--------|------|---------|
| GET, POST | `/api/skills` | List available skills / install a skill. |
| GET | `/api/skills/:name` | Skill details. |
| POST | `/api/skills/:name/activate` | Activate a skill. |
| GET, POST | `/api/agents/:agent_id/skills` | Per-agent install list / install. |
| DELETE | `/api/agents/:agent_id/skills/:name` | Uninstall a skill from an agent. |

Legacy aliases for skill list/install/uninstall are mounted under `/api/harness/agents/:agent_id/skills...`.

## Secrets

An in-VM secrets vault. Values are sealed at rest and only returned on explicit `?reveal=true` reads.

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/secrets` | List secret names and metadata (never values). |
| GET, PUT, DELETE | `/secrets/:name` | Read / write / delete one secret. |

## Processes

Scheduled automations (cron + prompt + config) and their run history, sealed at rest.

| Method | Path | Purpose |
|--------|------|---------|
| GET, POST | `/v1/processes` | List / create processes. |
| GET, PUT, DELETE | `/v1/processes/:id` | Read / update / delete a process. |
| POST | `/v1/processes/:id/trigger` | Trigger a process now. |
| GET | `/v1/processes/:id/runs` | Run history for a process. |

## Cloud nodes

Served only by a node started with `AURA_CLOUD_NODE=1` on a boxd machine (other nodes answer `404`). Such a node accepts no token until its hub claims it over boxd's authenticated `Exec` (`aura node claim --stdin`); after that it accepts only the hub's node token, and its project's mesh token on the mesh routes. The claim's answer (`NodeClaimed`) carries the node protocol the node speaks (`NODE_PROTOCOL`, also printed by `aura node protocol`); a hub gives no turns to a node that speaks an older one. It also lists what else the node serves (`features`, such as `turn_input`), which a hub uses only with nodes that list it. Wire types live in [`aura_core_protocol::cloud`](../crates/core/aura-core-protocol/src/cloud).

| Method | Path | Purpose |
|--------|------|---------|
| GET | `/v1/host` | The machine's `HostStats`: OS, addresses, CPU, memory, disk, the snapshot it came from. |
| POST | `/v1/sync/import` | Seed an agent's record (`SyncImport`): entries are checked and appended verbatim. |
| POST | `/v1/sync/seal/:agent_id` | Stop writing for an agent; returns its final head. `/tx` and `/v1/run` then refuse it. |
| PUT | `/v1/sync/session/:agent_id` | Make a session checkpoint the agent's current session, so its next run continues it (`SessionSaved`). Refused past the node's record or once sealed. |
| GET | `/v1/sync/session/:agent_id` | The agent's current session checkpoint, or `null`. Allowed once sealed, so Bring back can copy it. |
| POST | `/v1/sync/session/:agent_id/new` | Start a new session: ends the agent's runs and records a `SessionStart` (`SessionStarted`). |
| GET | `/v1/sync/traces?agent=` | The agent's newest trace runs on the node, whole (`TracePage`). |
| GET | `/v1/workspace/patch` | The working tree's changes since the hub last pulled (`refs/aura/base`; `HEAD` on a machine without it) as a `WorkspacePatch`: `base_commit`, the binary `patch`, the changed `files`, and the `tree` it was taken from, which the hub marks as pulled once the patch applies. The agent's own index is not touched. |
| GET | `/v1/workspace/branch-bundle?branch=` | One of the agent's `aura/` branches as a git bundle of its commits past what the hub seeded (`refs/aura/hub-head`), with the branch's tip in `x-aura-commit` and the number of commits in `x-aura-commits`. `204` when it has none, `400` for a name that is not an `aura/` branch, `409` when the workspace has no such branch or does not say what the hub seeded, `413` above 64 MiB. Nothing in the workspace changes. The hub asks for it when a machine without `origin` ships, and publishes the branch itself. |
| POST | `/v1/mesh/mail` | One message for an agent on this node (from the hub or a peer). |
| WS | `/v1/mesh` | The hub's socket: mail both ways, the project's directory, host stats, a hint when a hosted agent's record grows (`RecordCommitted`, which the hub answers by reading the record), what the hosted agents have under way when it changes (`Processes`: turns, with their run, and the agents they spawned), keep-alive. |

## Limits

Every route except `/health` sits behind the optional bearer-token gate. Mutating endpoints (`/tx`, `/v1/run`, `/api/write-file`, run pause/stop, and the safe-workspace writes) get a stricter per-IP rate limit. Request bodies default to a 1 MiB cap, with tighter per-route caps on endpoints that take small or no bodies.
