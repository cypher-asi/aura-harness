---
name: 'Postgres Phase 4: AURA_DB_MODE=primary'
overview: Make Postgres the record's truth behind AURA_DB_MODE=primary, with the local RocksDB store kept as the write-ahead buffer and cache. Primary turns on only after a clean verify at start; the default stays off. Shipped as three small PRs.
created_at: 2026-11-30T02:43:17Z
author: f62a6c118e42caf62cf77f4c5d6300b388d5cbada689aa3d0b32c8cabededc07
model: claude/claude-opus-5-5
machine: aura-rus205-f62a
todos:
- id: gate
  content: 'PR 1: StoreError::ReadOnly, ReadStore::turn_refusal, WriteGate on RocksStore, PgReads forwarding, tests; ship'
  status: pending
- id: status
  content: 'PR 2: SyncStatus (WriteGate impl, pending, header line) and writer/lease options in aura-store-shadow'
  status: pending
- id: primary-pass
  content: 'PR 2: primary pass and primary_check, live tests in tests/it/primary.rs; ship'
  status: pending
- id: mode
  content: 'PR 3: DbMode::Primary in aura-db with tests and changelog'
  status: pending
- id: app
  content: 'PR 3: db_shadow module dir with writer id file, verify gate, gate install, status ticker'
  status: pending
- id: ui
  content: 'PR 3: UiCommand::SetDbSync, terminal header, desktop routing, turn refusal in start_work'
  status: pending
- id: docs
  content: 'PR 3: postgres-migration.md and configuration.md updates, changelogs; ship'
  status: pending
- id: report
  content: Report the three PRs to COO2
  status: pending
---

# Postgres Phase 4: AURA_DB_MODE=primary

Make Postgres the record's truth behind AURA_DB_MODE=primary, with the local RocksDB store kept as the write-ahead buffer and cache. Primary turns on only after a clean verify at start; the default stays off. Shipped as three small PRs.

## Todos

- [ ] PR 1: StoreError::ReadOnly, ReadStore::turn_refusal, WriteGate on RocksStore, PgReads forwarding, tests; ship
- [ ] PR 2: SyncStatus (WriteGate impl, pending, header line) and writer/lease options in aura-store-shadow
- [ ] PR 2: primary pass and primary_check, live tests in tests/it/primary.rs; ship
- [ ] PR 3: DbMode::Primary in aura-db with tests and changelog
- [ ] PR 3: db_shadow module dir with writer id file, verify gate, gate install, status ticker
- [ ] PR 3: UiCommand::SetDbSync, terminal header, desktop routing, turn refusal in start_work
- [ ] PR 3: postgres-migration.md and configuration.md updates, changelogs; ship
- [ ] Report the three PRs to COO2

<!-- end of generated header: edit below -->

## Where Phase 3 left things

`docs/postgres-migration.md` (in `repos/aura-harness`) lists Phase 4 as "Postgres is the truth; the local store becomes the buffer and cache", mode `primary`. Today `aura-db`'s `DbMode::parse` turns `primary` down. `aura-store-shadow` already has the pieces Phase 4 builds on:

- `ShadowSync` copies each agent's record to Postgres in batches, under a 60 s writer lease. The lease's writer id is a new UUID for every process.
- `verify_all` and `VerifyReport::is_clean` are what `aura db verify` runs.
- `CheckedHeads` and `PgReads` serve read mode.

The kernel commits only to the local `RocksStore`, through the sealed `WriteStore` family. Nothing stops a commit to an agent whose lease another writer holds, and nothing reports how much is still waiting to sync.

Phase 4 keeps the kernel's commit path synchronous and local, as section 4 of the doc says. Postgres becomes the truth in three ways:

- **Who may write.** A device writes an agent only while no other writer holds that agent's lease and Postgres isn't ahead of it.
- **When it may switch.** Primary starts only after verify passes.
- **What is pending.** The local store is treated as a buffer: the app counts what is pending, shows it while the database is offline, and stops starting new turns when the buffer is full.

## Decisions taken here (safe defaults)

- **No pruning of the local store.** The local record stays whole as the cache. Cutting it down to "not yet in Postgres" deletes data and can't be undone, and D10 keeps local data, so it waits for a later, separate step.
- **No pull from Postgres into the local store.** Bodies are sealed with this device's key until the per-org data key exists, so no other device's rows could be opened anyway. In primary, an agent Postgres is ahead on, or that only Postgres has, is read-only on this device. Writing to it would split the record.
- **Verify gate.** Primary turns on, per process, only after `verify_all` comes back clean: the same rule `aura db verify` exits 0 on. If the check fails, the app logs it, warns in the UI and runs as `read`. If the database is down at start, the app also runs as `read`, retries every minute, and switches when a check passes. No mode change happens without verify passing.
- **Stable writer id.** The lease's writer id becomes a UUIDv7 kept in `<data dir>/.aura-db-writer`, for every mode that syncs. A restarted app takes back its own lease at once instead of waiting for it to lapse. In primary the lease lasts 10 minutes, renewed every 5 s pass, so a short outage doesn't hand the agent to anyone else.
- **Full buffer.** When the buffer is full (50,000 entries waiting), new turns don't start. The user is told why and can send again; nothing already committed is dropped. A turn already running is never cut off for this.
- **Where the status shows.** "Database offline, N changes waiting to sync" goes in the terminal header's status, at the right next to the sign-in. That is where the app's status already sits.

## PR 1: a write gate on the local store

Branch `postgres-primary-gate`. This PR is harness only, and nothing changes in any mode yet.

- `aura-store-record`: add `StoreError::ReadOnly { agent_id, why }`. Add `ReadStore::turn_refusal(&self, agent_id) -> Option<String>`, which returns `None` by default: why a new turn of the agent shouldn't start.
- `aura-store-db`: add a `WriteGate` trait (`refuse_append`, and `refuse_turn`, which by default returns whatever `refuse_append` does) in a new `rocks_store/gate.rs`. Add `RocksStore::set_write_gate`, kept in a `OnceLock`. The kernel's append paths in `rocks_store/append.rs` (direct, atomic, batch) check the gate before writing and fail with `ReadOnly`, writing nothing. `append_replica_batch` is overridden to skip the gate: it is the cloud mirror's path, and the machine's kernel is that agent's writer. `RocksStore`'s `turn_refusal` asks the gate.
- `aura-store-shadow`: `PgReads` forwards `turn_refusal`.
- Tests: a refused append writes nothing and says why, a replica batch still lands, and a store without a gate behaves exactly as before.

## PR 2: the primary sync

Branch `postgres-primary-sync`. This PR is the `aura-store-shadow` library, with live tests.

- `status.rs`: `SyncStatus`, shared and cheap to clone. It holds whether the database answered the last pass, the agents last known to be in Postgres and how far, the read-only agents with their reasons (held elsewhere, Postgres ahead, diverged), and the pending count. It implements `WriteGate`: `refuse_append` for read-only agents, and `refuse_turn` also when pending reaches the cap. `SyncStatus::line()` gives the header text.
- `sync.rs`: add `with_writer(Uuid)` and `with_lease(Duration)`.
- `primary.rs`: `ShadowSync::primary(status)`. Each pass reads Postgres's heads first; if they can't be read, it marks the database offline and recomputes pending from local heads. Agents only Postgres has become read-only. Each local agent syncs as in read mode, and its result decides its state:

| Result | Agent's state |
|---|---|
| `NotWriter` | read-only, held elsewhere |
| `Ahead` | read-only, Postgres ahead |
| `Diverged` | read-only, diverged |
| Other database errors | the database counts as offline; the agent is not made read-only |
| Success | writable again |

  `ShadowSync::primary_check()` runs `verify_all` and returns a refusal summary unless the report is clean.
- `tests/it/primary.rs`, in throwaway schemas through the existing `TestDb`:
  - A clean store passes the check and has nothing pending.
  - A mismatch fails the check.
  - A second writer's lease makes the agent read-only, and the kernel's append is refused.
  - An agent only in Postgres is read-only.
  - A dead pool counts as offline and the pending count rises with local commits.
  - The cap refuses turns but not appends.
  - A restarted sync with the same writer id takes its lease back.

## PR 3: AURA_DB_MODE=primary in the app

Branch `postgres-primary-mode`. This PR touches `aura-db`, `aura-app`, the UI and the docs.

- `repos/aura-db/crates/aura-db/src/mode.rs`: `DbMode::Primary` is parsed, `syncs()` and `reads()` are true for it, and there is a new `is_primary()`. The tests change to match. Its changelog entry goes in `repos/aura-db/changelog.d/`.
- `aura-app/src/db_shadow.rs` becomes `db_shadow/mod.rs`, plus `primary.rs` for the gate and switch, plus `writer.rs` for the writer id file. `start` also takes the data dir and the UI sender. In primary, setup runs `primary_check`:
  - When it passes, the app installs the `SyncStatus` as the store's write gate, runs the primary sync with the checked heads for reads and the 10 minute lease, and starts a small task that sends the header line whenever it changes.
  - When it fails, the app warns and runs as read.
- `event_loop/start_work.rs`: `turn_task` asks `state.hub.factory.store.turn_refusal(agent_id)` next to the local model check. On a refusal it shows why and gives the work up unstarted, as it does when the local model isn't running.
- `aura-ui`: add `UiCommand::SetDbSync(Option<String>)`. The terminal keeps it in `Account` and draws it in `render_header`'s status spans. The desktop router sends it to every tab and keeps it for tabs opened later (a new list slot).
- Docs: update `docs/postgres-migration.md` (the status line, section 4 for what is built and what waits, section 8's Phase 4 row) and `docs/configuration.md` (`AURA_DB_MODE=primary`).

## Checks for every PR

For each PR I run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of the crates I changed, and `bash scripts/check_file_size.sh`. The live suites run against a throwaway Postgres started with `.aura/queue-postgres.sh` (Docker is on this machine), each test in its own schema. Each PR gets a changelog entry named after its branch, and ships with `git_ship`.

## What could go wrong

- Adding a gate to the commit path could slow commits. The check is one `OnceLock` load and, in primary, one read-lock lookup, both taken before the append lock.
- An agent made read-only by mistake would stop its turns. Every refusal names the agent and the reason, and the next successful pass for that agent clears it.
- In `off`, `shadow` and `read` nothing changes except the stable writer id. No gate is installed in those modes.
