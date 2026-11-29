# Moving all state to Postgres

Status: **design, waiting for decisions** (section 10). Nothing is
migrated yet. PR 1 (`aura-db`, `aura db check`) only connects.

The goal: one canonical Postgres database on PlanetScale holds
everything aura keeps, for many users and organizations. Every row is
keyed by `org_id` and `user_id`. Nothing persistent stays on the
filesystem except what is configuration or part of a git repository
(section 1.3). A developer can point `DATABASE_URL` at their own Postgres
(`scripts/dev-postgres`); normally it points at PlanetScale.

## 1. What is stored today

Taken from the code at `b95538c4`. EXP71 is taking a fuller inventory;
this section takes its additions when they arrive.

### 1.1 RocksDB (`aura-store-db`), 27 column families

One database per data dir (`AURA_DATA_DIR`, or the app's data dir),
sealed with AES-256-GCM since #93. The families
(`rocks_store/open.rs`, `EXPECTED_COLUMN_FAMILIES`):

| Domain | Families | Keyed by | Notes |
|---|---|---|---|
| Kernel record | `record`, `agent_meta`, `inbox` | agent, seq | Append-only per-agent log of transactions; head seq; durable inbox. The invariants of section 3 apply here. |
| Memory | `memory_facts`, `memory_events`, `memory_procedures`, `memory_event_index`, `memory_config`, `agent_memories` | agent, id | Extracted and consolidated memories. |
| Agents and projects | `agents`, `projects`, `registry_meta`, `agent_skills`, `runtime_capabilities`, `user_tool_defaults` | agent / project | The registry (it also has an `agents.json` export). |
| Channels | `channels`, `channel_members`, `channel_posts` | channel, seq | Posts are append-mostly and large. |
| Processes | `processes`, `process_runs` | agent, process | Background jobs and their output. |
| Traces | `trace_runs`, `trace_steps`, `trace_index` | run, step | Large, append-only. |
| Workflows | `workflows`, `workflow_runs`, `workflow_run_events` | workflow, run | New in #238. |
| Secrets | `secrets` | name | Agent secrets, sealed. |

### 1.2 Files

| What | Where | Writer | Shape |
|---|---|---|---|
| Session checkpoints | `<data>/sessions/<agent>/` | `aura-agent::checkpoint` | JSON per session; saved often (#96). |
| File checkpoints (`/rewind`) | `<data>/checkpoints/` | `aura-app::file_checkpoints` | Copies of edited files. |
| Owed reports | `<data>/inbox-owed.json` | `aura-app` (#108) | JSON. |
| Channel post summaries | `<data>/channel-post-summaries.json` | `aura-app` | JSON. |
| Approval rules | `<data>/approvals.json` | `aura-app` | JSON. |
| Process history | `<data>/process_history.json` | `aura-app` | JSON. |
| Chat notes | `<data>/sessions/**/notes.jsonl` | `aura-app::chat_notes` | JSONL. |
| Gate attempts and replay criteria | `<data>/gate/attempts.jsonl`, `gate/replay_criteria.json` | `aura-gate-attempts`, `aura-app` | JSONL. |
| Recorded runs | `AURA_HOME/runs/<run>/` (`meta.json`, `log.json`, `steps.jsonl`, `record.jsonl`, `rewards.jsonl`, `summary.json`) | `aura-agent-trace` | Large; the training-data source. |
| Turn logs | `AURA_HOME/logs/<agent>/` | `aura-app::event_loop::trace` | Text and JSON. |
| Cloud hub | `AURA_HOME/cloud/` (`placements.json`, `snapshots.json`, per-agent `at-sleep.json`, mirrors) | `aura-engine-cloud` | JSON; the hub's own state. |
| Merge queue | `<repo cache>/merge-queue.json`, `merge-history.jsonl`, `*.lock` | `aura-exec-merge-queue` | JSON and JSONL, OS file locks. |
| Integrations | `<data>/integrations/config.json`, a sealed secrets file | `aura-engine-integrations` | JSON; secrets sealed. |
| Sign-ins | `AURA_HOME/auth/index.json`, `auth/secrets/*.json`, `credentials.json`, OS keychain | `aura-auth` | Tokens; keychain first. |
| Model lists | `plan_models.json`, `openrouter_models.json` | `aura-app` | Caches. |
| UI state | `tui.json`, `ui_selection.json` | `aura-ui-terminal`, `aura-app` | Per-device. |
| Node workspace | `workspace.json` | `aura-node` | Per machine. |

### 1.3 What stays a file

These are configuration, secrets the OS guards, or files inside a git
repository, not state aura keeps. Moving them would make them harder to
review, version or edit. Proposed to stay (decision D7):

- `.env`, `config.toml`, plugin and skill folders (user-authored config).
- `.aura/plans/*.plan.md`, `.aura/tasks/*.json`, `.aura/merge-queue.toml`:
  part of the project, committed with it.
- The workspace and its files (agents edit them).
- OS keychain entries and the local key that unseals the write-ahead
  buffer (section 4).
- Per-device UI state (`tui.json`, `ui_selection.json`) and model-list
  caches: per device by design; they could move later at no risk.

## 2. Schema and tenancy

### 2.1 Keys

- `orgs (org_id uuid PK, name, created_at)` and
  `users (user_id uuid PK, zos_user_id text UNIQUE, ...)`, with
  `org_members (org_id, user_id, role)`. A solo user gets a personal org
  (D5), so every row has an `org_id` even before teams exist.
- Every other table starts with `org_id uuid NOT NULL` and
  `user_id uuid NOT NULL` (the owner, or the actor for shared rows such as
  channel posts), and its primary key leads with `org_id`. Every index
  leads with `org_id`, so each query is a range scan inside one tenant.
- Ids that aura already makes stay as they are: `agent_id` is the 32-byte
  `AgentId` (`bytea`), sequence numbers are `bigint`, other ids are
  `uuid` or the existing string ids. Postgres doesn't mint them, so an
  import keeps them and offline writes need no round trip.
- Payloads that the code reads whole stay whole: `bytea` for sealed or
  binary values, `jsonb` only where the server needs to filter on a field.

### 2.2 Tables, by domain

| Table | Primary key | From |
|---|---|---|
| `agents`, `projects`, `agent_skills`, `runtime_capabilities`, `user_tool_defaults` | `(org_id, agent_id)` / `(org_id, project_id)` | registry families |
| `agent_heads` | `(org_id, agent_id)` | `agent_meta`: head seq, status, writer lease |
| `record_entries` | `(org_id, agent_id, seq)` | `record`; `tx_hash`, `prev_hash`, `kind`, `payload bytea` |
| `inbox` | `(org_id, agent_id, inbox_seq)` | `inbox` |
| `memories_*` | `(org_id, agent_id, id)` | the six memory families |
| `channels`, `channel_members`, `channel_posts` | `(org_id, channel_id[, seq])` | channel families |
| `processes`, `process_runs` | `(org_id, agent_id, process_id[, run])` | process families |
| `trace_runs`, `trace_steps` | `(org_id, run_id[, step])` | trace families, and `AURA_HOME/runs/` |
| `sessions` | `(org_id, agent_id, session_id)` | `sessions/` checkpoints |
| `file_checkpoints` | `(org_id, agent_id, checkpoint_id, path)` | `checkpoints/` (content-addressed blobs; D8) |
| `owed_reports`, `post_summaries`, `approval_rules`, `chat_notes`, `process_history` | `(org_id, user_id, ...)` | the `aura-app` JSON files |
| `workflows`, `workflow_runs`, `workflow_run_events` | `(org_id, workflow_id[, run_id, seq])` | workflow families |
| `merge_queue_entries`, `merge_history` | `(org_id, repo, entry_id)` / `(org_id, repo, merged_at, entry_id)` | merge-queue JSON/JSONL |
| `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` | `(org_id, agent_id)` / `(org_id, snapshot)` | `AURA_HOME/cloud/` |
| `integrations`, `integration_secrets` | `(org_id, user_id, integration_id)` | integrations config and secrets |
| `gate_attempts` | `(org_id, attempt_id)` | `gate/attempts.jsonl` |
| `turn_logs` | `(org_id, agent_id, at, id)` | `AURA_HOME/logs/` (D6) |
| `secrets` | `(org_id, user_id, name)` | `secrets` family, sealed |

Sign-in tokens (`aura-auth`) stay in the OS keychain: they belong to
one device's user, and putting refresh tokens in a shared server widens
who can spend them (D9).

### 2.3 Scale

PlanetScale's Postgres is one primary with replicas, not a sharded
cluster, so the levers are partitioning and indexes:

- The append-heavy tables (`record_entries`, `channel_posts`,
  `trace_steps`, `workflow_run_events`, `turn_logs`, `gate_attempts`) are
  `PARTITION BY HASH (org_id)` with 16 partitions to start. One tenant's
  rows stay together, a big org doesn't slow the rest, and a partition can
  later be moved or detached.
- Logs and traces also get time-based retention (D6); old runs can go to
  object storage with only their summary kept.
- `org_id` is the shard key if the data ever outgrows one primary
  (PlanetScale's sharded option, or Citus): every key already leads with
  it, so no query changes.
- Reads that the UI does constantly (an agent's head, its last N
  entries, a channel's last posts) are served by primary-key ranges, never
  scans.

### 2.4 Tenancy enforcement: app-enforced, with row-level security behind it

Recommendation: **both**.

- **App-enforced.** Every `aura-db` query takes a `Tenant { org_id,
  user_id }` value, and the query functions put it in the `WHERE`
  clause. No query is written without one. This is what makes it correct.
- **RLS as a second line.** Each table has a policy
  `USING (org_id = current_setting('app.org_id')::uuid)`, and every
  transaction starts with `SET LOCAL app.org_id = ...`. The role the app
  connects with doesn't own the tables, so the policies apply to it. A
  query that forgot its tenant then returns nothing, instead of another
  org's rows.
- Why not RLS alone: the policies depend on a session setting that the
  same code sets, so they don't protect against that code being wrong in
  the same place; and a hub legitimately serving several users of one org
  needs `user_id` checks that RLS expresses badly. Why not app-only: one
  missed `WHERE` is a cross-tenant leak, on a server every customer
  shares.
- The cost: `SET LOCAL` per transaction (cheap) and a policy check per
  row (cheap on indexed `org_id`).

## 3. The data access layer

### 3.1 The `Store` trait on Postgres

`aura-store-db`'s `ReadStore`/`WriteStore` are synchronous and called
from the kernel's commit path. Postgres calls are async and cross the
network. So the kernel does not talk to Postgres directly: it keeps
committing to a local store, and a background task carries the commits
to Postgres (section 4). `aura-db` gets an async `PgStore` with the same
operations, used by that task, by the import, and later by the hub and
web services, which have no local store.

How each invariant (rules section 7.2, `docs/invariants.md`) holds in
`PgStore`:

| Invariant | How |
|---|---|
| Atomic commit | A commit (entry, head move, inbox dequeue, capability change) is one Postgres transaction. Either all rows land or none. |
| Per-agent order, no gaps or duplicates | `record_entries` has `PRIMARY KEY (org_id, agent_id, seq)`. The commit reads `agent_heads` `FOR UPDATE`, checks that the entry's `seq` is `head + 1` and that its `prev_hash` is the head entry's hash, inserts it and moves the head, all in the one transaction. A duplicate fails on the key; a gap fails the check. |
| Single writer per agent | `agent_heads` carries a writer lease (`writer_id`, `lease_until`). A writer takes it with a conditional update and renews it; commits check it under the same row lock. Two hubs or devices can't both write one agent: the second gets a clear "agent is open elsewhere" error. The row lock already serializes commits; the lease makes the ownership visible and lets a crashed writer's lease lapse. |
| Deterministic replay | Replay reads `ORDER BY seq` from a fixed head, and payloads are stored as the exact bytes committed (sealed or not), so replay sees what the kernel committed. Hashes are verified on read, as today. |
| Idempotent flush | The flusher sends entries the local store has committed. An entry Postgres already has (same `seq` and hash) is skipped, so a retried batch can't duplicate. A different hash at the same `seq` is a split brain: the flush stops and reports it. |

### 3.2 Migrations and queries

- `sqlx migrate`, versioned files in `crates/store/aura-db/migrations/`
  (`0001_tenancy.sql`, `0002_record.sql`, ...), embedded with
  `sqlx::migrate!` and run by `aura db migrate`. Never edited once
  merged; a change is a new file. Each one runs inside a transaction, and
  destructive steps (drops, rewrites) are their own reviewed migration.
- Queries are `sqlx::query!`/`query_as!`, checked at compile time
  against `.sqlx/` offline data checked into the repo, so builds and CI
  never need a database (`SQLX_OFFLINE=true`). `cargo sqlx prepare
  --check` in CI catches stale offline data.
- Batch inserts use `UNNEST` arrays (one statement per batch).

## 4. Latency and offline

The event loop saves often (sessions on every change, #96; the record on
every commit), and the UI must never wait on the network. Recommendation:
**a local write-ahead buffer**.

- Writes go first to a local durable buffer: the existing sealed
  RocksDB, scoped down to "not yet in Postgres" plus a read cache. A
  commit returns once it is local, as now.
- A background flusher sends the buffer to Postgres in batches (up to
  500 rows or 200 ms, whichever comes first), in commit order per agent,
  and marks rows flushed. Batches are idempotent (section 3.1).
- Reads come from the local cache, filled from Postgres on open and kept
  current by the flusher; other devices' changes arrive through
  `LISTEN`/`NOTIFY` or a poll of `agent_heads`.
- When Postgres is unreachable, the app still starts and works, shows
  "offline: n changes waiting" in the footer, and catches up when it
  returns. The buffer is bounded only by disk; past a size limit it
  warns.
- The single-writer lease (section 3.1) keeps two devices from writing
  one agent while one of them is offline: a device that holds the lease
  can keep writing offline; another device opening that agent is refused
  until the lease lapses or is handed over.

The alternative, refusing to start without Postgres, is simpler (no
buffer, no catch-up) but makes every network blip stop the app and every
save wait on a round trip to PlanetScale (tens of ms from a laptop,
more on a train). It is listed as D2.

## 5. Cloud machines

Recommendation: **nodes go through the hub**; no database credential
ever reaches a machine.

- A cloud node already sends its record to the hub, which mirrors it
  (`hub/mirror.rs`). The hub becomes the writer to Postgres for its
  placed agents, with the same flusher. A machine sees only its own
  agent, as now.
- This keeps one place (the hub, on the user's computer or a service)
  holding the org's database credential, and a compromised machine can't
  reach any other row.
- The alternative, direct connections with a per-org Postgres role
  delivered the way plan tokens are (a boxd host-bound secret), saves the
  hop but puts a credential that can read the whole org on every
  machine. RLS limits it to the org, not to the agent. Listed as D3, for
  when machines must write without a hub up.

## 6. Encryption

PlanetScale encrypts storage and backups at rest and uses TLS in
transit. That protects against a stolen disk, not against anyone who can
query the database or restore a backup: PlanetScale's operators, a leaked
credential, or an over-broad role.

Recommendation: **keep app-side sealing for content columns.**

- Sealed (AES-256-GCM, the `SealCipher` from #93): record payloads,
  channel posts, memories, session checkpoints, chat notes, secrets,
  integration secrets, trace step bodies.
- In the clear, for indexes and joins: ids, `org_id`, `user_id`, seq,
  hashes, timestamps, kinds, sizes, statuses.
- The key is per org: a data key, wrapped by a key the org controls (a
  cloud KMS, or for solo users the OS keychain as today). The hub and the
  app unwrap it; Postgres never sees it. A user's devices get it when
  they sign in to the org (D4 decides where it lives).
- Cost: the server can't search sealed text, so full-text search of
  posts or memories would need a separate index built by the app.

## 7. Importing existing data

A one-time `aura db import`, per user, run on the machine that has the
data. Like #93's migration: copy, verify, and only then switch, keeping
the old data until the copy is proven.

1. **Plan.** Read the local store's families and the files of section 1.2
   and show counts; nothing is written yet.
2. **Copy.** In batches, in a fixed order (registry, then per-agent
   records in `seq` order, then everything else), with an
   `import_progress (org_id, user_id, source, cursor, done)` table as the
   checkpoint. Inserts are upserts on the natural key, so an interrupted
   import starts again from its checkpoint and repeats nothing.
3. **Verify.** Per source: the row count, and a hash over every row in
   key order, local against Postgres. For the record, every entry's hash
   chain is checked again on the Postgres side.
4. **Switch.** Only when every source verifies: the app starts using the
   buffer-plus-Postgres path. The local files and families stay, renamed
   under `imported-<date>/`, until the user removes them (`aura db import
   --forget-local`) or after a grace period they choose (D10).

Failure at any step leaves the app on its local data, and the next run
resumes. The import never deletes anything.

## 8. Rollout

Each phase is a few small PRs that keep main green, behind
`AURA_DB_MODE=off|shadow|primary` (default `off`).

| Phase | What | Mode |
|---|---|---|
| 0 | `aura-db`, `aura db check` (PR 1) | off |
| 1 | Tenancy tables, `aura db migrate`, `PgStore` for the record with its invariant tests | off |
| 2 | The flusher, writing in shadow: local stays the truth, Postgres gets a copy, a checker compares them | shadow |
| 3 | `aura db import` and its verification, per domain | shadow |
| 4 | Postgres becomes the truth; the local store becomes the buffer and cache (section 4) | primary |
| 5 | Each file store of section 1.2 moves, one domain per PR, through the same buffer | primary |
| 6 | The hub writes for cloud agents (section 5); old file paths removed after a release with the import | primary |

Tests:

- Unit tests and builds need no database: queries are checked against
  `.sqlx/` offline data.
- The `PgStore` suite (invariants: atomicity under injected failure,
  ordering, single writer, replay; the import's resume and verify) runs
  against a real Postgres. CI and the merge queue get a `postgres:17`
  service container, started with `scripts/dev-postgres/compose.yaml`,
  with `AURA_DB_TEST_URL` set. Without it the suite skips, as PR 1's live
  test does.
- No test touches PlanetScale. A staging database (a PlanetScale branch)
  is for manual checks before each mode switch.

## 9. Risks

- **The sync `Store` trait.** Making the kernel's commit path async is a
  large change; the buffer avoids it, at the cost of a second copy and a
  flusher to get right.
- **Write volume.** Sessions are saved very often; they need coalescing
  (only the latest pending checkpoint per session is flushed).
- **Split brain.** Two devices writing one agent offline is prevented by
  the lease, not resolved after the fact; a device without the lease is
  read-only for that agent.
- **Large blobs.** File checkpoints and run bundles can be large;
  Postgres rows over a few MB hurt. Content-addressed blobs in object
  storage with only their hashes in Postgres may be better (D8).

## 10. Decisions for the user

| # | Decision | Recommendation |
|---|---|---|
| D1 | Tenancy: RLS, app-enforced, or both | Both (section 2.4) |
| D2 | Database unreachable: local write-ahead buffer, or refuse to start | Buffer (section 4) |
| D3 | Cloud machines: through the hub, or direct with scoped roles | Through the hub (section 5) |
| D4 | Encryption: app-side sealing of content columns, and where the org key lives (KMS, keychain) | Seal content; KMS for orgs, keychain for solo users (section 6) |
| D5 | What `org_id` is for a solo user | A personal org created at sign-in |
| D6 | Logs and traces: in Postgres, or object storage with summaries in Postgres; and their retention | Postgres for summaries and recent runs, object storage past 30 days |
| D7 | What stays a file (section 1.3) | Config, repo files and per-device UI state stay |
| D8 | Large blobs (file checkpoints, run bundles): Postgres or object storage | Object storage, hashes in Postgres |
| D9 | Sign-in tokens: keep in the OS keychain, or move | Keep in the keychain |
| D10 | How long local data is kept after a verified import | Until the user removes it, prompted after 30 days |
| D11 | PlanetScale plan, region, and a staging branch | One region near most users, plus a branch for staging |
