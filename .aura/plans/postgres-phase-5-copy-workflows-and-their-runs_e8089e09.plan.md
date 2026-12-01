---
name: 'Postgres Phase 5: copy workflows and their runs'
overview: Add a Workflows domain to aura-store-shadow that copies the three workflow families (workflows, workflow_runs, workflow_run_events) to Postgres as sealed keyed rows, register it for the sync and `aura db verify`, and cover first copy, resume, verify clean and mismatch, and sealed columns with live tests on throwaway schemas.
created_at: 2026-11-30T03:49:24Z
author: 5f43bffd67b9c94ec4fec06addfd3db8be2b9c0bc9683de411a4880798768265
model: claude/claude-opus-5-5
machine: aura-rus201-5f43
todos:
- id: coord
  content: Check RUS205's reply about its WORKFLOWS group; stand down to tests-only if it keeps PR 5
  status: pending
- id: start
  content: git_start_task postgres-phase-5-workflows
  status: pending
- id: table
  content: Add Table::Workflows/WorkflowRuns/WorkflowRunEvents (10-12) in aura-db rows.rs
  status: pending
- id: domain
  content: 'Write domains/workflows/mod.rs: Workflows domain, families as stored, 8 MiB row cap'
  status: pending
- id: unit
  content: Unit tests in domains/workflows/tests.rs; re-exports; dev-dep aura-core-workflows; hakari
  status: pending
- id: register
  content: Register Workflows in aura-app db_shadow::domains()
  status: pending
- id: live
  content: 'Live tests tests/it/workflows.rs: first copy, resume, verify clean/mismatch, sealed, local untouched'
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md, and both changelog.d entries
  status: pending
- id: check
  content: fmt, clippy -D warnings, tests, file-size check in both workspaces
  status: pending
- id: ship
  content: git_ship and report the PR
  status: pending
---

# Postgres Phase 5: copy workflows and their runs

Add a Workflows domain to aura-store-shadow that copies the three workflow families (workflows, workflow_runs, workflow_run_events) to Postgres as sealed keyed rows, register it for the sync and `aura db verify`, and cover first copy, resume, verify clean and mismatch, and sealed columns with live tests on throwaway schemas.

## Todos

- [ ] Check RUS205's reply about its WORKFLOWS group; stand down to tests-only if it keeps PR 5
- [ ] git_start_task postgres-phase-5-workflows
- [ ] Add Table::Workflows/WorkflowRuns/WorkflowRunEvents (10-12) in aura-db rows.rs
- [ ] Write domains/workflows/mod.rs: Workflows domain, families as stored, 8 MiB row cap
- [ ] Unit tests in domains/workflows/tests.rs; re-exports; dev-dep aura-core-workflows; hakari
- [ ] Register Workflows in aura-app db_shadow::domains()
- [ ] Live tests tests/it/workflows.rs: first copy, resume, verify clean/mismatch, sealed, local untouched
- [ ] Update postgres-migration.md, configuration.md, and both changelog.d entries
- [ ] fmt, clippy -D warnings, tests, file-size check in both workspaces
- [ ] git_ship and report the PR

<!-- end of generated header: edit below -->

## How it works today

Phase 5 copies each local store to Postgres as a `Domain` of `aura-store-shadow` (#294, `0ac21809`). A domain lists its local rows as plain bodies under their keys. The shared sync in `domains/sync.rs` digests each one with the keyed BLAKE3 of the store key, seals it, and upserts only the rows whose digest Postgres lacks into `keyed_rows`. It deletes from the copy only the rows gone locally, all in one transaction per store. Because of that, an interrupted pass lands nothing and the next one repeats nothing. `domains/verify.rs` opens every copied row for `aura db verify` and primary's check. That code belongs to RUS205 and stays untouched here.

The workflows store (#238) is three sealed RocksDB families. Their key formats are in `aura-store-db/src/workflows/mod.rs`. `workflows` holds `w/`, `v/`, `t/` and `h/` rows, `workflow_runs` holds `r/` and `i/` rows, and `workflow_run_events` holds `{run_id}/{seq:010}` rows. `RocksStore::family_values` already lists a family with its values opened, on a primary or a secondary alike.

## Coordination with RUS205

RUS205 has an unmerged branch, `aura/postgres-workflows-copy-rus205` (`747f6061`). It is stacked on its memories and channels PRs and adds a `WORKFLOWS` family group with `Table` codes 10, 11 and 12. I messaged RUS205 asking it to drop that group so the same families don't end up with two domains. Until it answers, the build goes ahead with the same wire shape as its branch: the same table names and codes, the domain name `workflows`, and each row as the family's key and opened value. Whichever PR lands second then resolves to one copy of identical lines, and both write identical rows. If RUS205 answers that it keeps its PR 5, I stop building a second domain and ship only the tests on top of its group.

## The change

- `repos/aura-db/crates/aura-db/src/rows.rs` gains `Table::Workflows` (10, `workflows`), `Table::WorkflowRuns` (11, `workflow_runs`) and `Table::WorkflowRunEvents` (12, `workflow_run_events`). They go into `ALL` in code order between `UserToolDefaults` and `GateAttempts`, and the comment about the codes in flight shrinks to 6 to 9. `kind` is a plain smallint, so no migration is needed. If one is ever needed, it is named `0004_<name>.sql` like `0003_keyed_rows.sql`.
- `repos/aura-harness/crates/store/aura-store-shadow/src/domains/workflows/mod.rs` is the new module. It holds a `Workflows` domain built with `Workflows::new(Arc<RocksStore>)`, a `FAMILIES` list pairing each family with its table, and `TABLES`. Its `rows()` reads each family through `family_values` and keeps the rows as stored. It only reads, so nothing is deleted locally and nothing is copied down.
- On the blob rule: `MAX_ROW_BYTES` is 8 MiB, one blob chunk under section 2.4 of the doc. Run events are already cut to `SUMMARY_BYTES` (2 KB), and the full output stays in the agent's record through `record_seqs`, so in practice no row comes near the cap. Section 2.4 sends a value over the inline limit to `blobs`, and `blobs` isn't built yet. So a row over the cap fails the listing, naming its table and key, the way the gate store treats an oversized file. The pass then lands nothing, and the next pass tries again. The module docs say this and point to `blobs` arriving with sessions.
- `domains/workflows/tests.rs` holds the unit tests. They check that each family's rows are listed under their stored keys and decode to `Workflow`, `RunEvent` and `RunSummary`, and that an empty store lists nothing. They also check that the size check passes a row at the cap and refuses one over it with its table and key named (table-driven, no 8 MB writes), that a secondary lists the same rows, and that `TABLES` matches `FAMILIES`.
- In `domains/mod.rs` and `lib.rs`, the new code adds `mod workflows;` and re-exports `Workflows`.
- `aura-store-shadow/Cargo.toml` gets `aura-core-workflows` as a dev-dependency, used to build workflows and events in tests. After that, run `cargo hakari generate && cargo hakari manage-deps` and commit any change to `Cargo.lock`.
- The one registration line goes in `aura-app/src/db_shadow/mod.rs` `domains()`: `Arc::new(aura_store_shadow::Workflows::new(Arc::clone(store)))`, after the settings and before the gate store, in section 7.1's order. That single list feeds the sync in every mode that syncs (shadow, read, primary), primary's check and `aura db verify`. If it conflicts, keep both lines.

## Live tests

`tests/it/workflows.rs` is added with a `mod workflows;` line in `tests/it/main.rs`. It follows `tests/it/gate.rs`: a sealed local store from `sync::local()` and `TestDb` throwaway schemas, returning early without `AURA_DB_TEST_URL`.

- **First copy:** the first pass sends every row once and a second sends nothing. A new run event then sends only that event and the run's changed summary.
- **Resume:** an admin `CHECK (kind <> 12)` on `keyed_rows` makes the events table's put fail. The test asserts that none of the workflows or runs rows from that transaction landed. After the constraint is dropped, the resumed pass sends every row and the next one sends none. Rows deleted from the copy are sent again, and only those.
- **Verify clean:** the copy matches with every row counted. After a new event it is behind (two rows to sync) and still clean, and after a sync it matches again.
- **Mismatch:** a tampered `workflow_run_events` body is reported as bad. `first_bad` starts with `workflow_run_events/`, `primary_check` refuses with "the workflows copy has 1 bad row(s)", `repair_domains` resends one row, and primary passes.
- **Sealed columns:** the test checks kinds 10, 11 and 12, that every digest is `cipher.digest(plain)`, and that no body or digest shows the marker text in the workflow name, prompt or summaries.
- **Local data untouched:** a deleted workflow's `w/` and `t/` rows leave the copy, its runs stay, and the local rows are the same before and after each pass.

## Docs, changelogs, checks

- `docs/postgres-migration.md` gets the status line, the kind codes (`workflows` 10, `workflow_runs` 11, `workflow_run_events` 12), a 7.1 table row ("copied and verified, each family's rows as stored; a row over 8 MiB fails the pass until `blobs`") and the order of the rest. `docs/configuration.md` gets its list of stores.
- The changelog entries are `repos/aura-harness/changelog.d/postgres-phase-5-workflows-rus201.md` and `repos/aura-db/changelog.d/postgres-phase-5-workflows-rus201.md`.
- From `repos/aura-db`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test`. From `repos/aura-harness`, run `cargo fmt` and the same clippy command, plus `cargo test -p aura-store-shadow`, `cargo test -p aura-app db_` and `bash scripts/check_file_size.sh`. Run the live suite against a local Postgres if one is reachable, otherwise say so in the report. Then `git_ship` and report the PR.
