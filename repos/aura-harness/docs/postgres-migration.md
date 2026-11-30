# Moving all state to Postgres

Status: **decided, Phase 4 built for the record, Phase 5 in progress.** D1-D10 are decided
(section 10); D11 (PlanetScale plan and region) waits on the user, and
until then the design assumes a `main` production branch and a `dev`
branch for development and tests. Phase 1 added `aura-db` with tenancy
and the record store; Phase 2 (#270, #273) copies each agent's record to
Postgres in `AURA_DB_MODE=shadow`; Phase 3 adds `aura db verify`, which
compares that copy with the local store, and `AURA_DB_MODE=read`, in
which the app reads agents' records from that copy where it is verified,
falling back to local. Phase 4 adds `AURA_DB_MODE=primary`: once the copy
verifies clean, Postgres is the record's truth and the local store its
write-ahead buffer (section 4). Phase 5 copies the other stores, one per
PR (section 7.1): the registry, the agent settings, Gate's learning
data, the process history and approval rules, the sessions with their
chat notes, and the cloud state are copied and verified so far, and so is
the merge queue, out of order.
PR (section 7.1): the registry, the agent settings, the integrations,
Gate's learning data, the process history and approval rules, and the
cloud state are copied and verified so far, and so is the merge queue,
out of order.
data, the process history and approval rules, and the owed reports are
copied and verified so far, and so is the merge queue, out of order.
PR (section 7.1): the registry, the agent settings, the channels,
Gate's learning data, the process history and approval rules, and the
cloud state are copied and verified so far, and so is the merge queue,
out of order.
data, the process history and approval rules, the file checkpoint
metadata and the cloud state are copied and verified so far, and so is
the merge queue, out of order.
PR (section 7.1): the registry, the agent settings, the workflows,
Gate's learning data, the process history and approval rules, and the
cloud state are copied and verified so far, and so is the merge queue,
out of order.

The goal: one canonical Postgres database on PlanetScale holds everything
aura keeps, for many users and organizations. Every row is keyed by
`org_id` and `user_id`. What stays a file is listed in section 1.4. A
developer can point `DATABASE_URL` at their own Postgres
(`repos/aura-db/dev-postgres`); normally it points at PlanetScale.

`aura-db` is a project of its own, `repos/aura-db`, with its own
workspace; it depends on no harness crate, and the harness depends on
its crate (`repos/aura-db/crates/aura-db`) by path (`docs/monorepo.md`
section 10.7).

## 1. What is stored today

The inventory is EXP71's, read from `b95538c4` and checked again on
`1c0d66a6`. Locations: **D** is the data dir (hub: `--dir`, else
`AURA_DATA_DIR`, else `./aura_data`; node: `AURA_DATA_DIR`, else the
local data dir), **H** is `AURA_HOME` (`~/.aura`), **Q** is
`<git common dir>/aura`, **P** is a project's `.aura/`. The hub is one
user on one machine; a node runs one agent.

### 1.1 RocksDB at `D/db`: 27 column families

One database per process; only one process may open it. Values are
serde JSON (counters are big-endian `u64`), sealed per value with
AES-256-GCM (#93) except `agent_meta`, `memory_event_index` and
`trace_index`. Keys are plaintext. The hub's key is in the OS keychain
(`aura/store-key:<uuid>`, the uuid in `D/.aura-store-id`), else the
`0600` file `D/.aura-store-key`; a node's comes from its TEE key service.
`b95538c4` had 24 families; #238 (`8088323a`) added the three workflow
families.

| Families | Holds | Rate | Scope | Written on |
|---|---|---|---|---|
| `record` | Append-only agent log, full tool output | every tx; large, never pruned | agent | hub and node |
| `agent_meta` | Head seq, inbox head and tail, status, claim | several per tx | agent | both |
| `inbox` | Pending tx, deleted when committed | per message | agent | both |
| `runtime_capabilities`, `agent_memories` | Capability ledger; memories folded from the record (#201) | with a tx, in the append batch | agent | both |
| `memory_facts`, `memory_events`, `memory_procedures`, `memory_event_index`, `memory_config` | The memory manager's store | per turn | agent | **node only** |
| `agent_skills` | Installed skills | rare | agent | **node only** |
| `user_tool_defaults` | Tool permission policy | rare | user | node |
| `secrets` | The TEE secrets vault | rare | agent | node |
| `processes`, `process_runs` | Automations and their last 50 runs | per run | agent | node |
| `trace_runs`, `trace_steps`, `trace_index` | Trace metadata, steps (copying record rows), owner index | per step; high and large | run | hub |
| `agents`, `projects`, `registry_meta` | The registry | rare | user | hub |
| `channels`, `channel_members`, `channel_posts` | Channels, members, posts | posts per message | channel | hub |
| `workflows`, `workflow_runs`, `workflow_run_events` | Workflows and their runs (#238) | per run step | user/project | hub |

The hub never writes `memory_*` or `agent_skills`: it starts with no
memory manager (`aura-app/src/session/mod.rs`), and its memories are
kernel records in `record` and `agent_memories`. Its skills are files
under H. Only `aura-node` writes those families.

### 1.2 Files

| File | Holds | Rate | Where | Sealed today |
|---|---|---|---|---|
| `inbox-owed.json` | Owed reports, queued inbox work | every 200 ms while it changes | D | no |
| `sessions/<agent>/<ms>.json` | Session checkpoints (the whole conversation) | every turn; large | D | no |
| `sessions/<agent>/notes.jsonl` | Chat notes | append | D | no |
| `checkpoints/<agent>/...` | File checkpoints: metadata and copies of edited files | each editing turn; large | D | no |
| `processes/<id>.log` | Background command output | streaming | D | no |
| `process_history.json`, `approvals.json` | PROCESSES history; approval rules | on change | D | no |
| `integrations/config.json`, `integrations/secrets.sealed` | Integration settings; their keys | rare | D | secrets yes |
| `gate/attempts.jsonl`, `gate/replay_criteria.json` | Gate's learning data; replay criteria | per routed turn | D | no |
| `.aura-store-id`, `.aura-store-key`, `.aura-sealed`, `.aura-seal.lock` | Store key id, fallback key, marker, lock | once | D | key |
| `agents.json.migrated`, `agent_identity.txt` | The old registry, already in RocksDB | once | D | no |
| `credentials.json`, `auth/index.json`, `auth/<slot>.json`, `auth/vault.key`, `auth/locks/` (+ OS keychain) | Sign-in tokens, vault key, refresh locks (#199) | on sign-in and refresh | H | yes |
| `tui.json`, `plan_models.json`, `openrouter_models.json`, `ui_selection.json` | Model picks, last channel and agent | on change | H | no |
| `<name>.md`, `skills/` | Permanent agent definitions, skills | rare | H | no |
| `runs/<id>/...`, `blobs/` | Trace run bundles (CLI and evals) | per step; large | H | no |
| `logs/<agent>/log.json` | Run log, rebuilt from traces on request | per request | H | no |
| `cloud/placements.json`, `cloud/at-sleep.json` | Where each agent runs; work saved at a machine's sleep | on change | H | no |
| `cloud/snapshots.json`, `*.build.log`, `*.bundle` | Snapshot index, build logs, git bundles | per build or pull | H | no |
| `merge-queue.json`, `merge-history.jsonl` | Queue state and landings, under file locks shared by worktrees | every queue step | Q | no |
| `<cache>/aura/merge-queue/<repo>-<hash>/` | The queue's worktree, build cache, check logs | per check | cache | no |
| `plans/*.plan.md`, `tasks/*.json`, `merge-queue.toml` | Plans, task records, queue config | per change | P | no |
| Plugin cache | Installed plugins | rare | H | no |
| `llm-request-*.json`, `aura-boot-*.log`, `aura-prompt-*.md` | Diagnostic dumps, boot spill, editor drafts | temporary | temp | no |
| Node: `workspaces/<agent>/`, `workspace.json`, `/etc/aura/snapshot.json` | The agent's workspace, its metadata, the source snapshot | per turn / once | node | disk |

### 1.3 Logs

The terminal app installs no `tracing` subscriber, so its log lines go
nowhere today (a log file for it is RUS198's, separately). `aura -p` and
the desktop app log to stderr; a cloud node to `/var/log/aura/node.log`.
`tracing` logs stay out of Postgres. The run log `log.json` is rebuilt
from the trace tables when asked for, not stored.

### 1.4 What stays a file (D7)

- Git workspaces, and the copies of edited files a file checkpoint keeps
  (their metadata moves).
- Each repo's `.aura/` plans, tasks and `merge-queue.toml`: part of the
  repo.
- Build caches, the queue's worktree, git bundles, temp files.
- The local write-ahead buffer (section 4).
- Key material: the store and vault keys and the org key wraps, in the OS
  keychain, the #93 key-file fallback, or the TEE. Never in Postgres.
- Sign-in tokens (D9): the OS keychain or the sealed vault.
- `.env` and `config.toml`, user-authored config.

Everything else in 1.1 and 1.2 moves, including the merge queue and its
history, traces, sessions, inbox state, approvals, integrations, the
registry, channels, workflows and memory.

## 2. Schema and tenancy

### 2.1 Keys

- `orgs (org_id, name, personal, created_at)`, `users (user_id,
  zos_user_id UNIQUE, created_at)` and `org_members (org_id, user_id,
  role)`. Every user gets a personal org at first sign-in (D5), so every
  row always has a real `org_id`.
- Every other table has `org_id uuid NOT NULL` and `user_id uuid NOT
  NULL` (the owner, or the actor for shared rows such as posts), and its
  primary key or a leading index starts with `org_id`.
- New row ids are UUIDv7: time-ordered, so inserts land at the end of
  the index, and safe to shard on.
- Agents keep their 32-byte `AgentId` (`bytea`), and record entries are
  keyed `(org_id, agent_id, seq)`. A new id would break the agents' hash
  chains, their identity on cloud machines, and the import.
- Payloads read whole stay whole: `bytea` for sealed or binary values,
  `jsonb` only where the server filters on a field.

### 2.2 Tables, by domain

| Table | Primary key | From |
|---|---|---|
| `agents`, `projects`, `runtime_capabilities`, `user_tool_defaults` | `(org_id, agent_id)` / `(org_id, project_id)` | registry families |
| `agent_heads` | `(org_id, agent_id)` | `agent_meta`: head seq and hash, status, writer lease |
| `record_entries` | `(org_id, agent_id, seq)` | `record`; `tx_hash`, `prev_hash`, `kind`, sealed `body` |
| `inbox` | `(org_id, agent_id, inbox_seq)` | `inbox` |
| `memories`, `memory_*`, `agent_skills` | `(org_id, agent_id, id)` | `agent_memories`, and the node families (section 5) |
| `channels`, `channel_members`, `channel_posts` | `(org_id, channel_id[, seq])` | channel families |
| `processes`, `process_runs`, `process_logs` | `(org_id, agent_id, process_id[, run])` | process families, `processes/<id>.log` |
| `trace_runs`, `trace_steps` | `(org_id, run_id[, step])` | trace families, `AURA_HOME/runs/` |
| `sessions`, `chat_notes` | `(org_id, agent_id, session_id)` | `sessions/` |
| `file_checkpoints` | `(org_id, agent_id, checkpoint_id)` | `checkpoints/` metadata (the copies stay files) |
| `owed_reports`, `approval_rules`, `process_history` | `(org_id, user_id, ...)` | the `aura-app` JSON files |
| `workflows`, `workflow_runs`, `workflow_run_events` | `(org_id, workflow_id[, run_id, seq])` | workflow families |
| `merge_queues`, `merge_queue_entries`, `merge_history` | `(org_id, repo[, entry_id])` | `merge-queue.json`, `merge-history.jsonl` |
| `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` | `(org_id, agent_id)` / `(org_id, snapshot)` | `AURA_HOME/cloud/` |
| `integrations`, `integration_secrets` | `(org_id, user_id, integration_id)` | integrations config and secrets |
| `gate_attempts` | `(org_id, attempt_id)` | `gate/attempts.jsonl` |
| `secrets` | `(org_id, user_id, name)` | `secrets` family |
| `blobs` | `(org_id, hash, chunk)` | large tool output, bundles (section 2.4) |
| `import_progress` | `(org_id, user_id, source)` | not built: the copy is the import (section 7.1) |

**As built (Phase 5).** The small, mutable stores (the registry,
settings, placements and the like) share one table, `keyed_rows (org_id,
user_id, writer_id, kind, row_key, digest, body)`, keyed `(org_id,
writer_id, kind, row_key)` and partitioned like `record_entries`. `kind`
is the table of the list above (`aura_db::Table`, a closed enum with
stable codes). `rows.rs` is the one place a code is assigned: every
Phase 5 store's tables are listed there, built or not, and a test pins
the list, so stores written in parallel can't share a code.

| Codes | Store | Tables |
|---|---|---|
| 1-5 | Registry, agent settings | `agents`, `projects`, `registry_meta`, `runtime_capabilities`, `user_tool_defaults` |
| 6 | Memories | `memories` |
| 7-9 | Channels | `channels`, `channel_members`, `channel_posts` |
| 10-12 | Workflows | `workflows`, `workflow_runs`, `workflow_run_events` |
| 13-14 | Process history, approvals | `process_history`, `approval_rules` |
| 15 | Owed reports | `owed_reports` |
| 16-17 | Integrations | `integrations`, `integration_secrets` |
| 18-19 | Gate's learning data | `gate_attempts`, `gate_replay_criteria` |
| 20-21 | Sessions | `sessions`, `chat_notes` |
| 22 | File checkpoints | `file_checkpoints` |
| 25-27 | Cloud state | `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` |
| 40-41 | Merge queue | `merge_queues`, `merge_history` |
| 110-112 | Traces | `trace_runs`, `trace_steps`, `trace_index` |

The merge queue (40, 41) and the traces (110 to 112) were numbered
before the list, and a code doesn't move once assigned: the ranges
needn't be contiguous, only unique. 23 and 24 are free. Before the list, some branches copied rows under other
codes (Gate's at 13 and 14 for a while). Those rows exist only in dev
databases, since the mode's default is `off`: reset such a database's
`keyed_rows`, and the next pass copies every store again under its code.
Bodies are
stable codes): `agents` 1, `projects` 2, `registry_meta` 3,
`runtime_capabilities` 4, `user_tool_defaults` 5, `process_history` 13,
`approval_rules` 14, `owed_reports` 15, `gate_attempts` 18,
`gate_replay_criteria` 19; the merge queue's `merge_queues` 40 and
`merge_history` 41, numbered apart from the stores added in order. Bodies are
`runtime_capabilities` 4, `user_tool_defaults` 5, `channels` 7,
`channel_members` 8, `channel_posts` 9, `process_history` 13,
`runtime_capabilities` 4, `user_tool_defaults` 5, `workflows` 10,
`workflow_runs` 11, `workflow_run_events` 12, `process_history` 13,
`approval_rules` 14, `gate_attempts` 18, `gate_replay_criteria` 19,
`file_checkpoints` 22, `cloud_placements` 25, `cloud_snapshots` 26, `cloud_saved_patches` 27;
the merge queue's `merge_queues` 40 and `merge_history` 41, numbered
apart from the stores added in order. Bodies are
sealed, so separate tables would give the server nothing more to filter
on, and one shape keeps every statement a fixed constant that the
tenancy test checks. `writer_id` is the copying data directory's
`.aura-db-writer`: until the per-org key, a row opens only on the device
that sealed it, so each data directory keeps its own copy and none
deletes another's.

Large values go in `blobs (org_id, user_id, writer_id, kind, hash, chunk,
digest, body)`, keyed `(org_id, writer_id, kind, hash, chunk)` and
partitioned the same way (section 2.4). `hash` is a keyed hash of the
value's length and its chunks' digests, `digest` that of the chunk, and
`body` the chunk compressed with zstd, then sealed. `kind` is the table of
the rows that name the blob, so each store deletes only its own blobs;
`writer_id` for the same reason as in `keyed_rows`. The sessions store is
the first to use it: each file under `sessions/` is a row whose body is a
manifest (the file itself up to 64 KiB, else the blob's hash, its length
and its chunks' digests, or, over 50 MB, the hash and the file's path).

The merge queue's file locks become a row lock per repo (`SELECT ... FOR
UPDATE` on `merge_queues`, with a lease so a crashed holder's lapses).
The landing lease stays on the git remote, as today.

### 2.3 Scale

PlanetScale's Postgres is one primary with replicas, not sharded, so the
levers are partitioning, indexes and retention:

- The append-heavy tables (`record_entries`, `channel_posts`,
  `trace_steps`, `workflow_run_events`, `process_logs`, `gate_attempts`,
  `blobs`) are `PARTITION BY HASH (org_id)`, 16 partitions to start.
- `org_id` is the shard key if the data ever outgrows one primary: every
  key already leads with it.
- Retention (D6), configurable: kernel records forever, since replay needs
  them; traces 90 days; process and command logs 30 days.
- The UI's constant reads (an agent's head, its last N entries, a
  channel's last posts) are primary-key ranges, never scans.

### 2.4 Size (D8)

- Large values (tool output over the inline limit, bundles) go in
  `blobs`: content-addressed by hash, deduped, zstd-compressed, then
  sealed, in chunks of up to 8 MB so no single write holds a whole large
  value in memory. A record entry keeps the blob's hash, through
  `aura-store-record`'s inline-or-summary payload.
- Anything over 50 MB stays a file, and Postgres keeps its hash and path,
  so Postgres is still the one index.
- `trace_steps` stores `(agent_id, seq)` references to `record_entries`
  instead of copying their rows (D6).

### 2.5 Tenancy: both layers (D1)

- **App scoping.** Every `aura-db` query runs in a `TenantTx`, a
  transaction opened for one `Tenant { org_id, user_id }`; query
  functions take it, so there is no unscoped API. A test fails on any
  query that touches a tenant table without an `org_id` filter.
- **Row-level security as the backstop.** Every tenant table has RLS
  enabled and forced (`FORCE ROW LEVEL SECURITY`, so it binds the tables'
  owner too), with the policy `org_id = aura_current_org()`. Today
  `aura_current_org()` reads `app.org_id`, which `TenantTx` sets with
  `set_config(.., true)`: it lasts for the transaction only, so it works
  behind PlanetScale's transaction pooler.
- Superusers and roles with `BYPASSRLS` skip every policy. The app's
  role must be neither; `aura db check` warns when it is. The local dev
  Postgres user is a superuser, so the live tests connect as an ordinary
  role they create.
- **Credentials.** One shared credential is enough while there is one
  user and one org. Before a second org's data goes in, each org gets its
  own Postgres role, and a device gets only its org's role credential at
  sign-in. One migration then rewrites `aura_current_org()` to look the
  org up from `current_user` in `org_roles (role_name, org_id)`, and the
  setting is no longer trusted. Policies and queries don't change.
  PlanetScale makes roles through its dashboard or API, not over a plain
  connection, so issuing one is an admin step.
- **Opening to outside orgs** means a hosted data service in front of the
  database, so devices hold no database credential at all. It fits
  `aura-gateway`, which already does auth. Not built now.

## 3. The data access layer

### 3.1 The record store on Postgres

`aura-store-db`'s `ReadStore` and `WriteStore` are synchronous and on the
kernel's commit path. So the kernel keeps committing to the local store,
and a background flusher carries commits to Postgres (section 4).
`aura-db` stores record rows as opaque, already-sealed bytes with their
metadata; the harness's adapter maps `RecordEntry` to rows and seals
them. That keeps `aura-db` free of harness crates.

| Invariant | How |
|---|---|
| Atomic commit | A commit (entries, head move, inbox dequeue, capability change, memories) is one transaction: all rows land or none. So are today's other batches: enqueue (inbox and its tail), trace metadata and its index, members and their reverse index, and memory events and their index (two separate writes today). |
| Per-agent order, no gaps or duplicates | `PRIMARY KEY (org_id, agent_id, seq)`. The append locks the agent's `agent_heads` row `FOR UPDATE`, checks the batch's seqs run on from `head + 1` and its `prev_hash` chain starts at the head's hash, inserts and moves the head. A duplicate fails on the key, a gap on the check. |
| Single writer per agent | `agent_heads` holds a writer lease (`writer_id`, `lease_until`), taken with a conditional update and renewed. Appends check it under the row lock. A second writer gets "agent is open elsewhere"; a crashed writer's lease lapses. |
| Deterministic replay | Reads are `ORDER BY seq` from a fixed head, of the exact bytes committed; hashes are checked on read, as today. |
| Idempotent flush | Rows already there with the same seq and hash are skipped, so a retried batch is harmless. The same seq with another hash is a split brain: the flush stops and reports it. |

### 3.2 Migrations and queries

- `sqlx migrate`, versioned files in `repos/aura-db/crates/aura-db/migrations/`,
  embedded with `sqlx::migrate!()` and run by `aura db migrate`. Merged
  files are never edited; a change is a new file. On PlanetScale, migrate
  the `dev` branch first.
- Phase 1 uses runtime-checked `sqlx::query`. When the first compile-time
  `query!` arrives, its `.sqlx/` offline data is committed and builds run
  with `SQLX_OFFLINE=true`, so no build needs a database.
- Batch inserts use `UNNEST` arrays, one statement per batch.

## 4. Latency and offline (D2)

- Writes go first to a bounded, durable local write-ahead buffer: the
  existing sealed RocksDB, cut down to "not yet in Postgres" plus a read
  cache. A commit returns once it is local, as now.
- The flusher sends the buffer in batches (up to 500 rows or 200 ms), in
  commit order per agent, keeping order with no gaps or duplicates
  (section 3.1). High-rate writers are coalesced: only the latest pending
  session checkpoint, `owed_reports` state and `agent_heads` counters
  are sent.
- Reads come from the in-memory and local cache, filled from Postgres on
  open and kept current by the flusher; other devices' changes arrive by
  `LISTEN`/`NOTIFY` or a poll of `agent_heads`.
- Database down, or no database at start: aura starts and keeps working,
  and the footer shows "Database offline, N changes waiting to sync". At
  the buffer's cap, new turns pause until it drains; nothing is dropped.
- The writer lease keeps two devices from writing one agent while one of
  them is offline: a device without the lease has that agent read-only.

**Built in Phase 4, for the record** (`AURA_DB_MODE=primary`):

- Primary starts, per run, only after the same comparison `aura db
  verify` exits 0 on comes back clean (`ShadowSync::primary_check`). If
  it doesn't, the app warns and runs as `read`; while the database is
  down at start, it runs as `read` and tries again every minute.
- The kernel still commits to the local RocksDB, synchronously, as now;
  the sync sends each agent's new entries every five seconds, in order,
  under its writer lease. The lease's writer id is kept in
  `D/.aura-db-writer`, so a restarted app takes its own leases back at
  once; in primary the lease lasts 10 minutes, so a short outage hands no
  agent to another device.
- Each pass keeps a `SyncStatus`, which is the local store's write gate
  (`aura_store_db::WriteGate`). An agent is read-only on this device while
  another writer holds its lease, Postgres is ahead of it or disagrees
  with it, or only Postgres has it: its commits are refused with
  `StoreError::ReadOnly` and write nothing, and its new turns don't start.
  The next pass that syncs it frees it. The cloud mirror's replica batches
  skip the gate: the machine's kernel is that agent's writer.
- A database that doesn't answer makes no agent read-only. The terminal
  and desktop header show "Database offline, N changes waiting to sync"
  (the header, where the app's status sits, rather than the footer). At
  50,000 entries waiting, new turns don't start and the user is told why;
  a running turn's commits still land, and nothing is dropped. Turns are
  refused rather than paused, so nothing waits on its own: the user sends
  again.

**Waits for later steps:**

- Cutting the local store down to "not yet in Postgres": the local record
  stays whole as the cache. Deleting local data can't be undone, and D10
  keeps it, so it is a step of its own.
- Filling the cache from Postgres, and other devices' changes by
  `LISTEN`/`NOTIFY`: bodies are sealed with this device's key until the
  per-org data key exists (section 6), so no other device's rows open
  here yet. Until then, an agent another device wrote is read-only here.
- Coalescing high-rate writers and the 200 ms flush: they come with the
  domains of Phase 5.

## 5. Cloud machines (D3)

- Machines never connect to Postgres and hold no database credential. The
  hub is the only database client.
- A node keeps its live working state locally, sealed with its TEE key, as
  today. The "data stays in the VM" rule covers live state, not the
  long-term record: the hub holds the canonical copy. It receives node
  data in the clear over TLS, as it does now, and writes it to Postgres,
  sealing the private content with the org's key.
- The hub mirrors a node's record today, but not its memories or
  installed skills, which only nodes write. A new hub sync carries
  `memory_*` and `agent_skills` (rollout phase 6). A node's
  `migrate_legacy_facts` copies its old facts into the record once and
  keeps the old rows, so the import skips those rows.
- Revisit (scoped per-org credentials for machines) if the hub becomes the
  bottleneck; the cloud queue runner is the first candidate.

## 6. Encryption (D4)

- Everything: PlanetScale's encryption at rest, and TLS with
  `sslmode=verify-full`.
- Sealed in the app (AES-256-GCM, #93's `SealCipher`): message, prompt and
  tool bodies, record payloads, channel posts, memories, session
  checkpoints, chat notes, owed reports, secrets, integration secrets and
  trace step bodies. Session checkpoints, file checkpoints and
  `inbox-owed.json` are plaintext today and are sealed on the way in.
- In the clear, so they can be indexed: ids, `org_id`, `user_id`, seq,
  hashes, timestamps, kinds, states, sizes.
- Keys: a per-org data key seals the columns. It is handed to a device at
  sign-in and kept wrapped per device under a master key where #93 keeps
  its key (OS keychain, or the key-file fallback). The #93 key itself is
  per device, so it can't seal shared columns directly. The master key
  moves to a KMS together with the hosted data service.
- Sealed bodies and memories can't be searched on the server; search, if
  needed, is built by the app.

## 7. Importing existing data (D10)

A one-time `aura db import`, per user, run where the data is. Like #93's
migration: copy, verify, and only then switch, keeping the old data.

1. **Plan.** Read the local families and the files of section 1 and show
   counts; nothing is written.
2. **Copy.** In batches, in a fixed order (registry, then each agent's
   record in `seq` order, then the rest), checkpointed in
   `import_progress`. Inserts are upserts on the natural key, so an
   interrupted import resumes from its checkpoint and repeats nothing.
   Plaintext sources are sealed on the way in. The hub skips `memory_*`
   and `agent_skills` (section 1.1) and the legacy fact rows (section 5).
3. **Verify.** Per source: the row count, and a hash over every row in
   key order, local against Postgres. Record hash chains are checked again
   on the Postgres side.
4. **Switch.** Only when every source verifies. The local data is kept;
   after 30 days the user is asked whether to delete it. It is never
   deleted automatically.

A failure at any step leaves aura on its local data, and the next run
resumes.

**The record is imported already.** The shadow sync of Phase 2 sends
every entry Postgres doesn't have, old ones included, so turning on
`AURA_DB_MODE=shadow` imports an agent's whole record. Its verification
is `aura db verify [--dir <data dir>]`: for every agent either side has,
it compares Postgres with the local store entry by entry, down to the
opened body, and prints one line each (match; behind, a correct prefix
not synced yet; mismatch at entry N; ahead; only in Postgres), then a
summary. It exits non-zero on anything but a match or a copy behind.
It writes nothing: the local store is opened as a RocksDB secondary,
so the app may be running, with its log in a temporary folder; in
Postgres the tenant is looked up, never created, and no lease is taken.
A store that isn't encrypted yet or is part way through it is refused.
The other domains get their import and verification in their own PRs,
as each moves (Phase 5, section 7.1).

### 7.1 The other stores (Phase 5)

The copy is the import here too, so `import_progress` isn't built. Each
store is a `Domain` of `aura-store-shadow` that lists its local rows,
each a plain body under its key. Every sixth pass of the sync (30 s) is a
pass of the domains: each row's digest (BLAKE3, keyed with a key derived
from the store key, so it says nothing without it) is compared with the
copy's, the rows that differ are sealed and upserted, and the rows gone
locally are deleted, one transaction per store. A pass sends only what
differs, so an interrupted one resumes and repeats nothing. The first
pass of a run, and the pass before primary's check, also open every
copied row and send again any that isn't the local one, which puts right
a copy damaged in Postgres.

`aura db verify` gives a line per store after the agents' lines (match;
behind, with the rows still to sync; or bad rows, the first named by
table and key), then a summary. A store that is behind (rows not sent
yet, or changed or deleted since) is clean; a copied row that doesn't
open to the value its digest names is not, and keeps primary from
starting. Local data is never deleted and nothing is copied down.

| Store | Tables | Status |
|---|---|---|
| Registry | `agents`, `projects`, `registry_meta` | copied and verified |
| Agent settings | `runtime_capabilities`, `user_tool_defaults` | copied and verified, each family's rows as stored |
| Sessions and chat notes | `sessions`, `chat_notes`, `blobs` | copied and verified, each file under `sessions/` a row; over 64 KiB in 8 MB chunks in `blobs`, over 50 MB a file named by hash |
| Integrations | `integrations`, `integration_secrets` | copied and verified: each integration's `config.json` entry, and its credential from `secrets.sealed`, sealed like every body; sign-in tokens stay in the keychain or vault (D9) |
| Channels | `channels` (with slugs, legacy project links, seen marks and post summaries), `channel_members` (with the reverse index), `channel_posts` | copied and verified, each family's rows as stored; each pass lists every post and sends only the new ones |
| Workflows | `workflows` (with versions, schedules and webhooks), `workflow_runs` (with the run index), `workflow_run_events` | copied and verified, each family's rows as stored; a run sends its changed summary and new events. A row over 8 MB (one `blobs` chunk, section 2.4) fails the pass until `blobs` is built; run events hold summaries, so none comes near it |
| Gate's learning data | `gate_attempts`, `gate_replay_criteria` | copied and verified: each complete line of `gate/attempts.jsonl` by its line number, as stored (a last line without its newline waits for the next pass); each entry of `gate/replay_criteria.json` by its key, as compact JSON. A criteria file that doesn't parse fails the pass rather than delete the copy's rows |
| Process history and approval rules | `process_history`, `approval_rules` | copied and verified from the data dir's `process_history.json` (a row per finished process, keyed by start time and row id) and `approvals.json` (one row, the file as stored, so no project folder is in the clear) |
| File checkpoint metadata | `file_checkpoints` | copied and verified: each turn manifest `checkpoints/<agent>/turns/<ms>.json` by agent id and start (ms), as stored; the copies of edited files under `blobs/` stay files (D7). A manifest that can't be read fails the pass rather than delete the copy's rows |
| Cloud state | `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` | copied and verified, from the hub's `AURA_HOME/cloud`: each entry of `placements.json` and `snapshots.json` by `<field>/<entry>` (`agents/<hex>`, `records/<key>`; a field that isn't an object, `install`, by its name), as compact JSON; each agent's `at-sleep.json` by its agent id, as stored. An index file that doesn't parse fails the pass rather than delete the copy's rows; a saved patch over 50 MiB stays a file only (D8). Git bundles, recovery patches, build logs and the cloud build stay files (D7) |
| Merge queue | `merge_queues`, `merge_history` | copied and verified; the queue runs from its files under its file locks as before |

The order of the rest: agent memories, channels, workflows, owed
reports, sessions and chat notes (with blobs), file
The order of the rest: agent memories, workflows, owed
The order of the rest: agent memories, channels, owed
reports, integrations, sessions and chat notes (with blobs), file
checkpoint metadata, traces, and last the
| Owed reports | `owed_reports` | copied and verified: each entry of `D/inbox-owed.json`'s `owed` list, keyed `<agent hex>/<id>`, as compact JSON; an answered report leaves the copy at the next pass. The file's pending inbox (queued work, undelivered mail, running turns, threads, parked agents, flows) is Phase 6's. A file that doesn't parse fails the pass rather than delete the copy's rows |
| Merge queue | `merge_queues`, `merge_history` | copied and verified; the queue runs from its files under its file locks as before |

The order of the rest: agent memories, channels, workflows, integrations, sessions and chat notes (with blobs), file
checkpoint metadata, traces, cloud state, and last the
reports, integrations, sessions and chat notes (with blobs), traces, and last the
merge queue, which in Phase 5 is only copied and verified: its file
locks stay, and a row lock is a separate change, opt-in behind its own
setting, once primary has run cleanly for a while.

**The merge queue's copy.** The repos are those of the folders the
registry knows (every project's and agent's), each one's common git dir
found by reading `.git` and `commondir` on disk. Per repo, `merge_queues`
holds one row, `merge-queue.json` as stored with its live entries (so no
`merge_queue_entries` is built), and `merge_history` one row per line of
`merge-history.jsonl` up to the mark that queue file commits, as stored.
Both are keyed by a keyed hash of the common dir, the history's rows by
that and the line's index, so no local path is in the clear. The copy
takes no lock and writes, moves and deletes nothing in the queue's
folder. A queue file that isn't valid JSON is copied as it is, with every
whole history line; a file that can't be read, or is over its size cap,
fails the pass, which then sends and deletes nothing.

## 8. Rollout

Each phase is a few small PRs that keep main green, behind
`AURA_DB_MODE=off|shadow|read|primary` (default `off`). `read` is
`shadow` plus record reads from the copy: the sync verifies each agent's
whole record once per start, then trusts it up to what it has synced
(`CheckedHeads`), and drops the agent on any failed pass. The app's record
store (`KernelFactory.store`, what the UI reads agents' records with) is
then a `PgReads`: scans below an agent's checked head come from Postgres,
each row opened and matched to its seq and hash, and the rest from local;
a timeout (500 ms), a database error or a bad row reads locally, a bad row
drops the trust, and a timeout or error pauses Postgres reads for 30 s.
Postgres is queried on a thread of its own (`aura-db-reads`) with its own
runtime and pool, since `ReadStore` is synchronous. Writes, the kernels'
own store and `aura -p` stay local. `primary` is `read` once the copy
verifies clean, with the write gate and the offline buffer of section 4.

| Phase | What | Mode |
|---|---|---|
| 0 | `aura-db`, `aura db check` (#245) | off |
| 1 | Tenancy (orgs, users, personal orgs, RLS, `TenantTx`, `aura db migrate`), then the record store with its invariant tests | off |
| 2 | The flusher in shadow: local stays the truth, Postgres gets a copy, a checker compares them | shadow |
| 3 | `aura db verify` for the record (the shadow sync imports it, section 7); then the app reads records from Postgres, falling back to local | shadow, read |
| 4 | Postgres is the truth; the local store becomes the buffer and cache. Built for the record: the verify gate, the write gate, read-only agents, the offline line and the buffer's cap (section 4) | primary |
| 5 | Each file store of section 1.2 moves, one domain per PR, through the buffer, each with its import and verification (section 7) | primary |
| 6 | The hub writes for cloud agents, including the new sync of node memories and skills (section 5) | primary |
| 7 | Per-org roles (section 2.5), before a second org | primary |

Tests:

- Builds and unit tests need no database.
- The live suites (tenancy, RLS, the record store's invariants under
  injected failure, ordering, single writer, concurrency, replay; later
  the import's resume and verify) run against a throwaway local Postgres
  when `AURA_DB_TEST_URL` is set, each in its own schema. The merge queue
  gets a `postgres:17` service with it set.
- Nothing tests against PlanetScale. The `dev` branch is for manual checks
  before each mode switch.

## 9. Risks

- **The sync `Store` trait.** The buffer avoids making the kernel's commit
  path async, at the cost of a second copy and a flusher to get right.
- **Write volume.** Sessions, owed reports and head counters change very
  often; the flusher coalesces them.
- **Split brain.** Two devices writing one agent offline is prevented by
  the lease, not resolved afterwards.
- **Large blobs in Postgres.** Chunked at 8 MB, files over 50 MB; watch
  storage cost and vacuum on `blobs`.
- **One shared credential** until per-org roles (section 2.5).

## 10. Decisions

Decided by COO2 for the user, except D11.

| # | Decision | Decided |
|---|---|---|
| D1 | Tenancy | Both: app scoping through `TenantTx`, RLS as the backstop, a test against unscoped queries (2.5) |
| D2 | Database unreachable | A bounded local write-ahead buffer; never refuse to start; pause turns at the cap, never drop (4) |
| D3 | Cloud machines | Through the hub only; no database credentials on machines (5) |
| D4 | Encryption | At rest and `verify-full` TLS; content columns sealed with a per-org data key, wrapped under the #93-kept master key; KMS later (6) |
| D5 | Solo users | A personal org created automatically (2.1) |
| D6 | Logs and traces | In Postgres, trace steps deduped against `record`; records forever, traces 90 days, process logs 30 days, configurable (2.3, 2.4) |
| D7 | What stays a file | Section 1.4 |
| D8 | Large blobs | Postgres, compressed, content-addressed and deduped; over 50 MB a file referenced by hash (2.4) |
| D9 | Sign-in tokens | OS keychain or the sealed vault, not Postgres |
| D10 | Local data after import | Kept; after 30 days the user is asked; never deleted automatically (7) |
| D11 | PlanetScale plan, region, staging | **Open, with the user.** Assumed: a `main` production branch and a `dev` branch |
| D12 | Credentials | One shared credential for one org; per-org Postgres roles before a second; a hosted data service (`aura-gateway`) to open to outside orgs (2.5) |
| D13 | Ids | UUIDv7 for new rows; `AgentId` and `(org_id, agent_id, seq)` for the record (2.1) |
