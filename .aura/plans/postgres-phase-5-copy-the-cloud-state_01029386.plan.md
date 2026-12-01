---
name: 'Postgres Phase 5: copy the cloud state'
overview: Add a CloudState domain to aura-store-shadow that lists the hub's cloud placements, snapshot index and saved patches (AURA_HOME/cloud) as keyed rows, so the shared Phase 5 sync copies them to Postgres sealed and `aura db verify` checks them; key material, bundles and logs stay on disk.
created_at: 2026-11-30T03:49:06Z
author: fb29978512ec6888011d5883754054761b6ad1fef02081289c74e05f136283cd
model: claude/claude-opus-5-5
machine: aura-rus198-fb29
todos:
- id: branch
  content: Start a fresh branch with git_start_task and confirm Table codes with RUS205's reply
  status: pending
- id: tables
  content: Add CloudPlacements, CloudSnapshots, CloudSavedPatches to aura_db::Table
  status: pending
- id: domain
  content: Write domains/cloud/mod.rs (CloudState) and export it
  status: pending
- id: unit-tests
  content: Unit tests in domains/cloud/tests.rs
  status: pending
- id: register
  content: Register CloudState in db_shadow::domains() via a pub(crate) cloud_home()
  status: pending
- id: live-tests
  content: 'Live tests in tests/it/cloud.rs: first copy, resume, verify clean/mismatch, sealed columns'
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md and both changelogs
  status: pending
- id: checks
  content: fmt, clippy, tests (live on a Docker Postgres if possible), file size check
  status: pending
- id: ship
  content: git_ship and report the PR to COO2
  status: pending
---

# Postgres Phase 5: copy the cloud state

Add a CloudState domain to aura-store-shadow that lists the hub's cloud placements, snapshot index and saved patches (AURA_HOME/cloud) as keyed rows, so the shared Phase 5 sync copies them to Postgres sealed and `aura db verify` checks them; key material, bundles and logs stay on disk.

## Todos

- [ ] Start a fresh branch with git_start_task and confirm Table codes with RUS205's reply
- [ ] Add CloudPlacements, CloudSnapshots, CloudSavedPatches to aura_db::Table
- [ ] Write domains/cloud/mod.rs (CloudState) and export it
- [ ] Unit tests in domains/cloud/tests.rs
- [ ] Register CloudState in db_shadow::domains() via a pub(crate) cloud_home()
- [ ] Live tests in tests/it/cloud.rs: first copy, resume, verify clean/mismatch, sealed columns
- [ ] Update postgres-migration.md, configuration.md and both changelogs
- [ ] fmt, clippy, tests (live on a Docker Postgres if possible), file size check
- [ ] git_ship and report the PR to COO2

<!-- end of generated header: edit below -->

## Where this fits

Phase 5 copies the stores besides the record one PR at a time (`repos/aura-harness/docs/postgres-migration.md`, section 7.1). The shared machinery is RUS205's and stays untouched: a store is a `Domain` in `aura-store-shadow` that lists its local rows (table, key, plain body); `ShadowSync` digests each body with the store's keyed BLAKE3, seals it, upserts only the rows whose digest differs and deletes rows gone locally, one transaction per store, every sixth pass. That is what makes the copy background, sealed, keyed-hash diffed and resumable without repeats. `aura db verify` and primary's check pick up every domain that `aura-app`'s `db_shadow::domains()` returns. Gate's learning data (`domains/gate/`, merged in `0e513516` and renumbered in `a702eaf7`) is the template followed here.

The cloud store lives in the hub's cloud home, `AURA_HOME/cloud` (`aura-app/src/event_loop/cloud/mod.rs`, `cloud_home()`), not in the data dir. It holds:

- `placements.json`: the `PlacementFile` (placed agents by hex id, each project's last placement, the install id), written atomically by `CloudHub::save_placements`.
- `snapshots.json`: the `SnapshotIndex` (snapshot records by key), written atomically.
- `<agent hex>/at-sleep.json`: the `SavedPatch` taken at a machine's sleep, written via temp file and rename.
- Files that stay on disk (D7, D8): `<agent hex>/branch-*.bundle` git bundles, `changes-*.patch` recovery files, `bin/aura`, build logs. Nothing under the cloud home is key material; the store and vault keys are elsewhere and are never read.

No migration is needed: the rows go in the existing `keyed_rows` table, so #294's migration naming convention isn't exercised. Local files are only read, never written or deleted, and nothing is copied down. The default mode stays `off`.

## Table codes

Three new `aura_db::Table` variants in `repos/aura-db/crates/aura-db/src/rows.rs`: `CloudPlacements`, `CloudSnapshots`, `CloudSavedPatches`, named `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` as in section 2.2. Main has 1 to 5 and Gate's 18 to 19; RUS205's in-flight branches take 6 to 17. I asked RUS205 which codes are mine; unless it answers otherwise the codes are **25, 26 and 27**, leaving 20 to 24 for sessions and chat notes, file checkpoint metadata and traces, which come before the cloud state in section 7.1. `Table::ALL` grows to include them in code order, and the existing uniqueness test covers them. If rows.rs conflicts at merge, keep every side's variants.

## The CloudState domain

A new module `repos/aura-harness/crates/store/aura-store-shadow/src/domains/cloud/mod.rs` (with `tests.rs` beside it), exported as `CloudState` from `domains/mod.rs` and `lib.rs`. It is built with `CloudState::in_dir(cloud_home)`, its `name()` is `cloud`, and `rows()` lists:

- `cloud_placements` and `cloud_snapshots`: the two index files are parsed as JSON objects and flattened generically, without depending on `aura-engine-cloud`'s types. Each top-level field whose value is an object gives a row per entry keyed `<field>/<entry key>` (`agents/<hex>`, `projects/<id>`, `records/<snapshot key>`); any other field gives one row keyed `<field>` (`install`). Bodies are the value as compact JSON, so one agent's change sends one row.
- `cloud_saved_patches`: each directory of the cloud home whose name is an agent id (`AgentId::from_hex`) and holds `at-sleep.json` gives one row keyed by the 32-byte agent id, its body the file as stored.

Failure modes, written in the module docs:

- A missing cloud home or file has no rows.
- An index file that isn't a JSON object, or is over a 64 MiB cap, fails the listing, so the pass fails and no copied row is deleted (as Gate's criteria file).
- A saved patch over 50 MiB is skipped with a `tracing::debug!` line: D8 keeps anything over 50 MB a file, and blobs aren't built yet. A patch that vanishes between listing the directory and opening it is skipped.

The file reader is a small capped `read_capped` of its own, since Gate's is private to its module and that module isn't mine to change. Functions stay under 50 lines and files under 500.

## Registration

One line in `aura-app/src/db_shadow/mod.rs` `domains()`, after Gate's: `Arc::new(aura_store_shadow::CloudState::in_dir(crate::event_loop::cloud_home()))`. Using the hub's own `cloud_home()` keeps the path identical to the hub's, including its fallback; that needs `cloud_home` made `pub(crate)` and re-exported from `event_loop/mod.rs` (`pub(crate) use cloud::cloud_home;`), two visibility-only edits. Because `aura db verify` and primary's check use the same `domains()`, the store is verified and gates primary with no further change. If the line conflicts with another store's registration, keep both.

## Tests

Unit tests in `domains/cloud/tests.rs`, no database:

- Placements and snapshot files flatten to the expected keys and compact bodies, and two listings of the same files are equal.
- A damaged index file fails the listing; a missing home lists nothing.
- Saved patches are keyed by agent id; bundles, `changes-*.patch`, non-agent directories and stray files are not rows; an oversized patch is skipped (cap passed in so the test file stays small).

Live tests in `aura-store-shadow/tests/it/cloud.rs` (plus `mod cloud;` in `tests/it/main.rs`), on `TestDb`'s throwaway schemas, returning early without `AURA_DB_TEST_URL`:

- First copy sends every row once, a second pass sends nothing, a changed placement sends one row, and a removed saved patch deletes its copy while the local tree is untouched.
- Resume: rows deleted from Postgres mid-way are the only ones sent on the next pass.
- Verify is clean when matching and when behind; a tampered body is a bad row named `cloud_placements/...`, refuses `primary_check`, and `repair_domains` resends it.
- Sealed columns: no body or digest contains the plain marker, digests equal `cipher.digest(plain)`, and no bundle bytes reach Postgres.

## Docs and changelog

- `docs/postgres-migration.md`: the intro's list, the codes in section 2.2's "As built", a row in section 7.1's table for the cloud state (what is copied, what stays a file and why), and cloud state removed from "the order of the rest".
- `docs/configuration.md`: add the cloud state to the two "so far" lists.
- Changelog entries `repos/aura-harness/changelog.d/<branch tail>.md` and `repos/aura-db/changelog.d/<branch tail>.md`, named after the branch `git_start_task` creates.

## Checks and shipping

Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-store-shadow -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-store-shadow`, `bash scripts/check_file_size.sh`; from `repos/aura-db`: `cargo test` and clippy. For the live tests, try a throwaway `postgres:17` with Docker and set `AURA_DB_TEST_URL`; if Docker can't run, the merge queue's Postgres service runs them. No dependency changes are expected, so hakari stays as is. Then `git_ship` and report the PR to COO2.
