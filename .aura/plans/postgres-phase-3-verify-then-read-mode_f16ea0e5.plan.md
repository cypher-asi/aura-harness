---
name: 'Postgres Phase 3: verify, then read mode'
overview: Add `aura db verify`, which compares the Postgres shadow copy of every agent's record with the local store and reports each mismatch. Then add `AURA_DB_MODE=read`, where the app's record-tail reads come from Postgres for entries it has checked, and fall back to local on any error. The default stays `off`.
created_at: 2026-11-29T23:43:28Z
author: f62a6c118e42caf62cf77f4c5d6300b388d5cbada689aa3d0b32c8cabededc07
model: claude/claude-opus-5-5
machine: aura-rus205-f62a
todos:
- id: db-lookups
  content: 'aura-db: find_personal_org, heads query and live tests'
  status: pending
- id: secondary
  content: 'aura-store-db: RocksStore::open_secondary with test'
  status: pending
- id: verify-all
  content: 'aura-store-shadow: Verification.agent, verify_all, VerifyReport, live tests'
  status: pending
- id: app-verify
  content: 'aura-app: local_store::open_secondary and db_verify module'
  status: pending
- id: cli-verify
  content: 'aura-cli: aura db verify with render and test'
  status: pending
- id: pr1-docs-ship
  content: Docs, changelogs, checks; git_ship PR 1
  status: pending
- id: mode-read
  content: 'aura-db: DbMode::Read and tests'
  status: pending
- id: checked-heads
  content: 'aura-store-shadow: CheckedHeads and verify-before-trust in sync_all'
  status: pending
- id: pg-reads
  content: 'aura-store-shadow: PgReads reader thread, fallbacks, tests'
  status: pending
- id: app-wiring
  content: 'aura-app: db_shadow returns reads; record_reads into KernelFactory'
  status: pending
- id: pr2-docs-ship
  content: Docs, changelogs, checks; git_ship PR 2 on a fresh branch
  status: pending
---

# Postgres Phase 3: verify, then read mode

Add `aura db verify`, which compares the Postgres shadow copy of every agent's record with the local store and reports each mismatch. Then add `AURA_DB_MODE=read`, where the app's record-tail reads come from Postgres for entries it has checked, and fall back to local on any error. The default stays `off`.

## Todos

- [ ] aura-db: find_personal_org, heads query and live tests
- [ ] aura-store-db: RocksStore::open_secondary with test
- [ ] aura-store-shadow: Verification.agent, verify_all, VerifyReport, live tests
- [ ] aura-app: local_store::open_secondary and db_verify module
- [ ] aura-cli: aura db verify with render and test
- [ ] Docs, changelogs, checks; git_ship PR 1
- [ ] aura-db: DbMode::Read and tests
- [ ] aura-store-shadow: CheckedHeads and verify-before-trust in sync_all
- [ ] aura-store-shadow: PgReads reader thread, fallbacks, tests
- [ ] aura-app: db_shadow returns reads; record_reads into KernelFactory
- [ ] Docs, changelogs, checks; git_ship PR 2 on a fresh branch

<!-- end of generated header: edit below -->

## Where Phase 2 left things

Phase 2 (#270, #273) added the `aura-store-shadow` crate. Its `ShadowSync` copies every agent's local record to Postgres in batches, sealed, using `aura-db`'s record store. With `AURA_DB_MODE=shadow` the terminal and desktop app run it every five seconds (`aura-app/src/db_shadow.rs`). The crate already has a checker, `ShadowSync::verify_agent` in `verify.rs`, which compares one agent entry by entry down to the opened body. Nothing calls it, and nothing reads from Postgres. `DbMode` in `repos/aura-db/crates/aura-db/src/mode.rs` knows `off` and `shadow`, and refuses `primary`.

Section 8 of `docs/postgres-migration.md` names Phase 3 "`aura db import` and its verification". For the record, the shadow sync already is the import: it sends every existing entry, not only new ones. So this phase builds the verification, and then the first reads from Postgres, as COO2 asked. Importing the other domains moves to each domain's own PR in Phase 5. The doc gets rewritten to say so.

The work ships as two PRs, each green on its own.

## PR 1: `aura db verify`

`aura db verify [--dir <data dir>]` opens the local store, connects to `DATABASE_URL` as the signed-in zOS user's tenant, and prints one line per agent:

- **match**: the same head, every entry equal.
- **behind**: Postgres has a correct prefix and is not synced yet. This is reported but is not a mismatch.
- **mismatch at entry N**: the entries differ.
- **ahead**: Postgres has more entries than the local store.
- **only in Postgres**: the agent has no local record.

It ends with a summary. The exit status is non-zero when there is any mismatch, an ahead agent, an agent only in Postgres, or a read error, so scripts can use it. Without a URL, without a zOS sign-in, or when the user has no org in Postgres yet, it says why and suggests `AURA_DB_MODE=shadow`.

**It writes nothing anywhere.** The app may be running and holding the RocksDB lock, so the local store is opened as a RocksDB *secondary* instance. A secondary reads the primary's files and writes only its own info log, into a scratch directory under the temp dir that is deleted when verify finishes. RocksDB supports a secondary next to a live primary; its read-only mode is not supported alongside one. On the Postgres side verify needs a tenant lookup that creates nothing. `ensure_personal_org` creates the org when it is missing, so `aura-db` gets a read-only lookup.

Changes:

- `aura-db`: add `find_personal_org(pool, zos_user_id) -> Option<Tenant>`, reusing `signin.rs`'s `existing` in a transaction that is rolled back. Add `heads(tx) -> Vec<(AgentKey, Head)>` with a new scoped `HEADS` query (`WHERE org_id = $1`), and add it to `queries::ALL` so the unscoped-query test covers it. Also add a live test for each.
- `aura-store-db`: add `RocksStore::open_secondary(primary, scratch, cipher)` in `rocks_store/open.rs`, with the same column families and options, `max_open_files(-1)` as RocksDB requires, and `try_catch_up_with_primary` once. Writes through it fail in RocksDB itself. A unit test checks that a secondary opened next to a live primary sees the primary's entries and that a write through it fails.
- `aura-store-shadow`: give `Verification` an `agent` field. Add `ShadowSync::verify_all() -> VerifyReport`, which runs every local agent through `verify_agent` and adds the agents that only Postgres has (from `heads`). Add `VerifyReport::is_clean()`. One agent's read error doesn't stop the others. The live tests (skipped without `AURA_DB_TEST_URL`) cover a clean copy, a diverged history, an agent that is behind, and one only in Postgres.
- `aura-app`: add `local_store::open_secondary(data_dir, db_path, scratch, &keys)`. It refuses a store that isn't sealed (no `.aura-sealed` marker), a store mid-migration, or a missing key, and it never creates a key, a store id or a marker. It checks the key with `seal_migration::check_key`. A new `db_verify.rs` module exports `verify(data_dir) -> anyhow::Result<VerifyReport>`, which ties together the key, the secondary, `AuthManager::owner()`, `DbConfig` and `find_personal_org`. Unit tests cover the refusals on temp dirs.
- `aura-cli`: add `DbSubcommand::Verify { dir }` and a pure `render(&VerifyReport) -> String` with a unit test. The data dir is `--dir`, else `AURA_DATA_DIR`, else `./aura_data`, as the app does.
- Docs and changelogs: the `aura db` paragraph in `docs/configuration.md`, sections 7 and 8 of `docs/postgres-migration.md`, and `changelog.d/<branch>.md` in both `repos/aura-harness` and `repos/aura-db`.

## PR 2: `AURA_DB_MODE=read`

`read` is everything `shadow` does, plus record reads from Postgres. Local stays the truth and the only thing written. The reads served from Postgres are those through `KernelFactory.store` (`aura-app/src/event_loop/agents/kernel.rs`), the store the app reads agents' records with for the UI: opening a session and rebuilding chat on an agent switch (`read_for_switch`), side panels, lists and accounting. The kernel's own store and its commit path are untouched, and so is the first read at startup, which happens before Postgres is connected.

**What may come from Postgres.** Postgres serves only entries this process has checked. A new `CheckedHeads` map (agent to seq) is shared by the sync and the reader. In read mode, `sync_all` runs `verify_agent` on an agent the first time it sees it, before syncing it. If the prefix matches and Postgres is not ahead, the agent's checked head is set to Postgres's head after the sync. Every later sync that succeeds moves it forward. Any sync error for the agent (diverged, ahead, not the writer) removes it, so it is verified again on the next pass. The record is append-only, so entries at or below the checked head can't change on either side.

**The reader.** `PgReads` in `aura-store-shadow/src/reads/` implements `ReadStore`. Every method is delegated to the local `RocksStore`, including the ones with defaults, so local optimisations are kept. The one exception is `scan_record(agent, from, limit)`:

1. With no checked head for the agent, no reader connected yet, the reader paused, or `from` above the checked head, it reads local.
2. Otherwise it asks Postgres for `from ..= min(checked, from + limit - 1)`. Each row must open with the store's cipher, decode to a `RecordEntry` with the row's seq and hash, and run in order with no gap, giving exactly the expected count.
3. The entries above the checked head come from the local store. The result is the same list a local `scan_record` would return.
4. Any failure reads local instead. That covers a timeout, a database error, a row that won't open or decode, and a short or out-of-order result. A bad row also removes the agent from `CheckedHeads`. A timeout or connection error pauses Postgres reads for 30 seconds, so a database that is down costs one wait and not one per read.

`ReadStore` is synchronous and its callers run both on blocking threads and on the runtime. So Postgres is queried from a dedicated `aura-db-reads` thread with its own current-thread Tokio runtime and its own pool, because a sqlx pool is tied to the runtime that made it. Callers send a request and wait with `recv_timeout`: 500 ms, and the same timeout on the query. The thread runs each request as a task, so reads overlap up to the pool's limit, and it drops requests whose caller has already given up. It logs once at info when the first read is served from Postgres, warns on the first fallback of each kind, and logs at debug after that.

Changes:

- `aura-db`: add `DbMode::Read`, parsed from `read`. Update the message for `primary` and for typos to "use off, shadow or read", with tests.
- `aura-store-shadow`: add `CheckedHeads`, `ShadowSync::with_checked`, the verify-before-trust step in `sync_all`, and `PgReads`, which uses a connect closure so the live tests can hand it the test role's options. Unit tests without a database check that local is used when nothing is checked and when no reader is connected. Live tests check that:
  - Reads equal the local ones.
  - The tail past the checked head comes from local.
  - A tampered body, written with an admin `UPDATE` in the throwaway schema, falls back to local and drops the agent's trust.
  - A reader that can't connect reads local.
- `aura-app`: in `db_shadow.rs`, `refusal` treats `Read` like `Shadow`. `start` returns `Option<Arc<dyn ReadStore>>`, a `PgReads` in read mode, and the setup task connects its reader once the tenant is known. A new `record_reads` field on `HubSide` and `HubSetup` holds it (`None` in headless and its tests). `KernelParts::into_factory` uses it when it is set, and the store otherwise.
- Docs and changelogs: the `AURA_DB_MODE` row in `docs/configuration.md`, the mode list and rollout table in `docs/postgres-migration.md` (`off|shadow|read|primary`), and changelog fragments in both projects.

## Decisions I made, open to change

- The new mode is named `read`. The doc's `primary` is kept for when Postgres becomes the truth.
- Only `scan_record` on the UI's record store reads from Postgres. Single-entry and descending reads, the kernel, and `aura -p` stay local.
- Read mode verifies each agent's whole record once per start before trusting it. On a very large store this costs one full background read of both sides. That is fine for an opt-in mode and is noted in the docs.
- Verify opens the live store as a RocksDB secondary. Its only writes go to a temp scratch directory that it deletes afterwards.

None of these needs the user before building. D11 (the PlanetScale plan) stays open and doesn't block this. Nobody's default changes, and no test touches real user data: everything runs on temp dirs and throwaway schemas.

## Checks before each ship

Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-store-db -p aura-store-shadow -p aura-app -p aura-cli`, and `bash scripts/check_file_size.sh`. Run from `repos/aura-db`: `cargo clippy --all-targets -- -D warnings` and `cargo test`. If a dev Postgres can be started, also run the live suites with `AURA_DB_TEST_URL`; the merge queue runs them either way. Then run `cargo hakari generate && cargo hakari manage-deps` if any dependency changed, which isn't expected.
