---
name: 'Postgres Phase 5, store 11: traces'
overview: Copy the trace families (trace_runs, trace_steps, trace_index) to Postgres as keyed rows through a new `Traces` domain of aura-store-shadow, with record rows deduped against the record, 90-day retention in the copy, and registration with the sync, primary and `aura db verify`.
created_at: 2026-11-30T03:36:01Z
author: 6dd736ba7a4f113092531d1d78f683dd0dc189fd189af400830b80992f08c3e4
model: claude/claude-opus-5-5
machine: aura-rus209-6dd7
todos:
- id: branch
  content: git_start_task postgres traces copy on fresh main
  status: pending
- id: tables
  content: Add TraceRuns/TraceSteps/TraceIndex to aura_db::Table (codes per RUS205, default 110-112)
  status: pending
- id: domain
  content: 'Write domains/traces: mod.rs, keys.rs, retention.rs, dedupe.rs; re-export Traces'
  status: pending
- id: unit-tests
  content: 'Unit tests: keys, retention, dedupe and cache'
  status: pending
- id: register
  content: Register Traces in aura-app db_shadow::domains() with the RecordRow derivation
  status: pending
- id: live-tests
  content: 'Live tests in tests/it/traces.rs: first copy, resume, verify, sealed, dedupe, retention'
  status: pending
- id: verify
  content: Run tests against docker postgres:17, clippy, fmt, file size check
  status: pending
- id: docs
  content: Docs rows in postgres-migration.md and both changelog.d entries
  status: pending
- id: ship
  content: git_ship and report the PR
  status: pending
---

# Postgres Phase 5, store 11: traces

Copy the trace families (trace_runs, trace_steps, trace_index) to Postgres as keyed rows through a new `Traces` domain of aura-store-shadow, with record rows deduped against the record, 90-day retention in the copy, and registration with the sync, primary and `aura db verify`.

## Todos

- [ ] git_start_task postgres traces copy on fresh main
- [ ] Add TraceRuns/TraceSteps/TraceIndex to aura_db::Table (codes per RUS205, default 110-112)
- [ ] Write domains/traces: mod.rs, keys.rs, retention.rs, dedupe.rs; re-export Traces
- [ ] Unit tests: keys, retention, dedupe and cache
- [ ] Register Traces in aura-app db_shadow::domains() with the RecordRow derivation
- [ ] Live tests in tests/it/traces.rs: first copy, resume, verify, sealed, dedupe, retention
- [ ] Run tests against docker postgres:17, clippy, fmt, file size check
- [ ] Docs rows in postgres-migration.md and both changelog.d entries
- [ ] git_ship and report the PR

<!-- end of generated header: edit below -->

## Where this fits

Phase 5 copies each local store to Postgres as a `Domain` of `aura-store-shadow` (#294, `0ac21809`; `docs/postgres-migration.md` section 7.1). RUS205's shared code already does the hard part: every sixth pass lists a domain's rows, compares keyed BLAKE3 digests with the copy in `keyed_rows`, seals and upserts what differs, deletes what is gone locally, one transaction per domain, and `verify_all` opens every row. So this store is a listing of local rows plus one registration line; the shared sync and verify code (`domains/sync.rs`, `domains/verify.rs`) is not touched.

Traces live in three RocksDB families written by `aura_store_db::TraceStore` (`crates/store/aura-store-db/src/traces.rs`): `trace_runs` (`meta/{run}`, `summary/{run}`), `trace_steps` (`{run}/{s|w|r}/{n:020}`, where `r` rows are `RecordRow` projections of kernel record entries) and `trace_index` (`{owner hex}/{run}`, empty values, plaintext). All three are read with `RocksStore::family_values`, which opens sealed values and works on a secondary, so `aura db verify` needs no special case.

Build on a fresh branch from `git_start_task("postgres traces copy")`, i.e. `aura/postgres-traces-copy-rus209`.

## Table codes in aura-db

Add `Table::TraceRuns` (`trace_runs`), `Table::TraceSteps` (`trace_steps`) and `Table::TraceIndex` (`trace_index`) to `repos/aura-db/crates/aura-db/src/rows.rs`, extending `ALL`, `code` and `name`. The index is kept as its own table so the copy is lossless: rebuilding it needs `owner_of`, which is agent-layer code. No migration is needed (`kind` is a plain smallint in `0003_keyed_rows.sql`); if one ever is, it follows #294's `NNNN_name.sql`.

Several stores land in parallel and would collide on "the next code", so I asked RUS205 and default to a block per store number: traces take **110, 111, 112**. If RUS205 answers with another allocation, use that instead. `ALL` stays in code order, so the existing uniqueness test still holds.

## The Traces domain

A new module `crates/store/aura-store-shadow/src/domains/traces/`, split so no file nears 500 lines:

- `mod.rs` holds `Traces` and its `Domain` impl (name `traces`, tables the three above). `Traces::new(store, record_row)` takes the store and a `RecordRowOf = fn(&RecordEntry) -> Option<Vec<u8>>`; `with_retention(Duration)` and `with_clock(fn() -> SystemTime)` exist for configuration and tests. `RETENTION` is 90 days.
- `keys.rs` parses the run id out of each family's key (`meta/`/`summary/` prefix, the part before the first `/` of a step key with its kind tag, the owner and run of an index key). A key that doesn't parse is copied as is, never dropped.
- `retention.rs` gives a run's start: `started_at_ms` from its meta JSON, else the 11-hex-digit millisecond prefix of the run id (`new_run_id`), else unknown. A run started before `now - retention` is not listed, so the shared pass deletes it from the copy; a run of unknown age is kept. Nothing local is deleted.
- `dedupe.rs` handles D6. For each `r` row it reads `seq` from the row's JSON and, for each owner of the run in `trace_index` that parses as an `AgentId`, reads the local entry with `ReadStore::get_record_entry`. If `record_row(&entry)` equals the row's bytes exactly, the row is listed as a small reference body, `{"record_ref":{"agent_id":"<hex>","seq":n}}`, pointing at `record_entries (org_id, agent_id, seq)`. Otherwise (no such entry, `RecordEntryNotFound`, or bytes that differ) the row is listed in full, so dedupe never loses data. Other store errors fail the listing and the pass retries.
- Because trace rows are immutable once written, decisions are cached per row key together with the plain bytes they were made for (`Mutex<HashMap<..>>`, rebuilt each pass so it only holds current rows). A cache hit requires the bytes to be equal, so it cannot change what is listed; it only spares a record read per row per 30-second pass.

`domains/mod.rs` gets `mod traces; pub use traces::{Traces, RecordRowOf, RETENTION};` and `lib.rs` re-exports `Traces`. No new dependencies: `aura-core-types`, `aura-store-db` and `serde_json` are already there.

## Registration

`aura-store-shadow` is store layer and cannot depend on `aura-agent-trace`, so the derivation is passed in where the domain is registered, in `domains()` of `crates/surface/aura-app/src/db_shadow/mod.rs`, appended to the list:

```rust
Arc::new(aura_store_shadow::Traces::new(Arc::clone(store), |entry| {
    serde_json::to_vec(&aura_agent_trace::RecordRow::from_entry(entry)).ok()
})),
```

This is the exact encoding `DbSink::records` stores (`serde_json::to_vec` of `RecordRow::from_entry`). The same `domains()` feeds shadow, read and primary syncs and `aura db verify`, so the store shows up in verify's report and gates primary with no other change. The default mode stays `off`. If this line conflicts with another store's, keep both.

## Tests

Unit tests in `traces/tests.rs` against a sealed temp `RocksStore` written through `TraceStore`, with a fake derivation and fixed clocks:

- Key parsing for each family, and that unparseable keys are kept.
- Retention: a run older than 90 days is left out (its meta, summary, steps and index row), a younger one and one of unknown age are listed, and the local rows are untouched.
- Dedupe: a matching `r` row becomes a reference, a row with no entry or different bytes stays in full, and a cache hit with changed bytes is re-decided.

Live tests in a new `tests/it/traces.rs` (plus `mod traces;` in `tests/it/main.rs`), each in a throwaway schema through the existing `TestDb`, returning early without `AURA_DB_TEST_URL`:

- First copy: two runs are copied, a second pass sends nothing, verify matches.
- Resume: rows deleted from the copy as admin (a copy part way) plus a new local run are sent exactly once, then a pass sends zero.
- Verify clean and mismatch: a behind copy is clean; a tampered body is `Bad` with `first_bad` naming `trace_steps/`, `primary_check` refuses, and `repair_domains` puts it right.
- Sealed columns: no Postgres body contains a marker string from a step, each opens with the store's cipher to the local plain, and digests are 32 bytes.
- Dedupe: the copied `r` row opens to a `record_ref` naming the agent and seq, and one without an entry opens to the full row.
- Retention: with a later clock, a copied run past 90 days is deleted from the copy while the local store still has it.

Run them against a local `postgres:17` started with docker (`AURA_DB_TEST_URL` set), plus `cargo test -p aura-store-shadow`, `cargo test -p aura-db` in `repos/aura-db`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check` and `bash scripts/check_file_size.sh`.

## Docs and changelog

Add a Traces row to the store table of section 7.1 and the three codes to section 2.2's list in `repos/aura-harness/docs/postgres-migration.md`, keeping edits to those lines. Changelog entries go in `repos/aura-harness/changelog.d/postgres-traces-copy-rus209.md` and `repos/aura-db/changelog.d/postgres-traces-copy-rus209.md`. Then `git_ship` and report the PR to COO2.

## What could go wrong

- A domain pass is one transaction (shared code), so the first trace pass of a large history is big; retention bounds it, and an interrupted pass lands nothing and resends next time. Raised with RUS205 rather than changed here.
- Retention is configurable in code (`with_retention`) but has no setting yet; the registration uses the 90-day default.
- Table codes could still clash if RUS205 allocates differently; the build follows its answer if one arrives.
