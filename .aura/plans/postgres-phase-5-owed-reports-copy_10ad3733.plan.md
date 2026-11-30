---
name: 'Postgres Phase 5: owed reports copy'
overview: Copy the owed reports in `D/inbox-owed.json` to Postgres as sealed keyed rows (`Table::OwedReports`, code 15). It runs in the background in every mode that syncs, and `aura db verify` checks it. The pending-message inbox (queued work, outbox, running, threads, parked, flows) is left for Phase 6.
created_at: 2026-11-30T03:48:10Z
author: 12b454a38568b934cdf9eb4a4900ba12ae094cbb5bf11917268e899b2f1615cf
model: claude/claude-opus-5-5
machine: aura-rus199-12b4
todos:
- id: table
  content: Add Table::OwedReports (15, owed_reports) in aura-db rows.rs
  status: pending
- id: domain
  content: Write domains/owed/mod.rs OwedReports domain and export it
  status: pending
- id: unit
  content: Unit tests in domains/owed/tests.rs
  status: pending
- id: register
  content: Register OwedReports in aura-app db_shadow::domains()
  status: pending
- id: live
  content: 'Live tests in tests/it/owed.rs: first copy, resume, verify, mismatch, sealed, secondary'
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md and both changelog.d entries
  status: pending
- id: check
  content: Run fmt, clippy, tests and the file size check
  status: pending
- id: ship
  content: git_ship and report the PR to COO2
  status: pending
---

# Postgres Phase 5: owed reports copy

Copy the owed reports in `D/inbox-owed.json` to Postgres as sealed keyed rows (`Table::OwedReports`, code 15). It runs in the background in every mode that syncs, and `aura db verify` checks it. The pending-message inbox (queued work, outbox, running, threads, parked, flows) is left for Phase 6.

## Todos

- [ ] Add Table::OwedReports (15, owed_reports) in aura-db rows.rs
- [ ] Write domains/owed/mod.rs OwedReports domain and export it
- [ ] Unit tests in domains/owed/tests.rs
- [ ] Register OwedReports in aura-app db_shadow::domains()
- [ ] Live tests in tests/it/owed.rs: first copy, resume, verify, mismatch, sealed, secondary
- [ ] Update postgres-migration.md, configuration.md and both changelog.d entries
- [ ] Run fmt, clippy, tests and the file size check
- [ ] git_ship and report the PR to COO2

<!-- end of generated header: edit below -->

## Context

Phase 5 copies each store besides the record into `keyed_rows` through an `aura-store-shadow` `Domain` (#294, `docs/postgres-migration.md` section 7.1). The shared sync code already does the work: it compares keyed BLAKE3 digests, seals and upserts the rows that changed, deletes the ones gone, runs one transaction per domain and sends only what differs, so an interrupted pass resumes without repeats. It also handles verify, repair and the primary check. RUS205 owns that code, and I don't touch it. A store PR adds a `Table` variant, a domain module, its exports and one line in `aura-app`'s `db_shadow::domains()`, which feeds both the sync and `aura db verify`. Gate's learning data (`src/domains/gate/`, merged in 0e513516) is the template I'm following.

The owed reports live in `D/inbox-owed.json`, the inbox's saved file, which `aura-app/src/event_loop/inbox/saved/file.rs` (`SAVED_FILE`, `Snapshot`) writes atomically. That file also holds the queued work, the outbox, running turns, threads, parked agents and flows. Those are the pending-message inbox and wait for Phase 6, so only the `owed` array is copied.

RUS205 has an unopened branch, `aura/postgres-owed-copy-rus205`, which copies the whole file as one row and is stacked on an unmerged chain. I've told RUS205 that I'm building this on main's shape instead. If it objects, I'll follow its answer.

## The table code

- `Table::OwedReports` gets code 15, named `owed_reports`, in `repos/aura-db/crates/aura-db/src/rows.rs`. PR #298 reserves 15 to 17 for owed reports and integrations, and #297 takes 13 and 14 for process history.
- `Table::ALL` must stay in code order, which a unit test checks. On main today Gate sits at 13 and 14, so 15 goes after it. If #298 (Gate moves to 18 and 19) lands first, `OwedReports` goes before Gate. When a conflict comes up I keep both sides and reorder.
- No migration is needed, because `keyed_rows.kind` only checks `kind > 0`. So the #294 naming convention doesn't come into play.

## The domain

There is a new module, `repos/aura-harness/crates/store/aura-store-shadow/src/domains/owed/mod.rs`, with its unit tests in `owed/tests.rs`.

- `pub struct OwedReports { data_dir }` gets `in_data_dir`, `of_store(&RocksStore)` (the parent of `<data dir>/db`, which works for the app and for verify's secondary alike) and `data_dir()`, the same as `GateLearning`.
- `Domain::name()` is `"owed reports"`, and `tables()` is `[Table::OwedReports]`.
- `rows()` reads `inbox-owed.json` with a cap of 8 MiB, the app's `MAX_BYTES`, through a private copy of gate's capped read (gate's is private to its module). A missing file has no rows.
- The file is parsed as a JSON object with an `owed` array. Each entry gives one row, keyed by the UTF-8 bytes of `<agent hex>/<id>`, with the entry as compact JSON for its body. Versions 1 and 2 both carry these fields.
- An owed report is removed from the file once it's answered, and the sync then deletes it from the copy. Two entries with the same key keep the last one, which is the shared `by_table` rule; ids are random, so this shouldn't happen.
- These fail the listing, so the pass fails and none of the copy's rows are deleted: a file that isn't JSON, has no `owed` array, has an entry without a string `agent` or `id`, or is over the cap. The app's next save rewrites the file. Nothing in the module writes or deletes a local file.
- The exports are `mod owed; pub use owed::OwedReports;` in `domains/mod.rs`, and `OwedReports` in `lib.rs`'s `pub use domains::{...}`.

## Registration

One line is added to `repos/aura-harness/crates/surface/aura-app/src/db_shadow/mod.rs` `domains()`, after Gate: `Arc::new(aura_store_shadow::OwedReports::of_store(store)),`. Using `of_store` means it doesn't depend on #297 changing `domains()` to take a `data_dir`. On a conflict I keep both lines. `aura db verify` picks the store up through the same function.

## Tests

The unit tests in `owed/tests.rs` cover these cases:
- There is one row per owed entry, keyed `agent/id`, and its body is the entry's compact JSON.
- Queued work, the outbox and the other parts of the file give no rows.
- A missing file gives no rows.
- A file that isn't JSON or has no `owed` array is an error.
- An entry without an id is an error.
- A file over the cap is an error.
- A version 1 file reads.

The live tests in `tests/it/owed.rs`, registered in `tests/it/main.rs`, return early without `AURA_DB_TEST_URL` and use `TestDb` throwaway schemas and `sync::local()`:
- **First copy:** each row is sent once, and a second pass sends nothing. An added report sends one row, and an answered one deletes one.
- **Resume:** a damaged file fails the pass and nothing lands. Once fixed, every row is sent. Rows deleted from the copy are sent again, and only those.
- **Verify:** a matching copy is clean (Match). A new local report makes it Behind, which is still clean. After the next pass it matches again.
- **Mismatch:** a tampered body is Bad, with `first_bad` starting `owed_reports/`, and the primary check refuses with "the owed reports copy has 1 bad row(s)". The repair sends it again, and the primary check then passes.
- **Sealed columns:** bodies and digests never show a marker string, digests are `cipher.digest(plain)`, and kinds are code 15.
- **Secondary:** a RocksDB secondary lists the same rows.

## Docs and changelogs

- In `repos/aura-harness/docs/postgres-migration.md`: the Phase 5 summary sentence, the kind code list (`owed_reports` 15), a section 7.1 row for owed reports (the `owed` entries of `D/inbox-owed.json`, keyed by agent and id, compact JSON, with the pending inbox in Phase 6), and "owed reports" taken out of "The order of the rest".
- In `repos/aura-harness/docs/configuration.md`: the `AURA_DB_MODE` row's "so far the registry, the agent settings and Gate's learning data" adds the owed reports.
- New changelog entries: `repos/aura-db/changelog.d/postgres-phase-5-owed-reports-rus199.md` (`Table::OwedReports` (15)) and `repos/aura-harness/changelog.d/postgres-phase-5-owed-reports-rus199.md`, which says the default stays `off`, nothing is copied down and no local file is changed.

## Checks and ship

From `repos/aura-harness` I run `cargo fmt`, `cargo clippy -p aura-store-shadow -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-store-shadow` (the live tests too, if a local Postgres and `AURA_DB_TEST_URL` are available) and `bash scripts/check_file_size.sh`. From `repos/aura-db` I run `cargo test` and clippy. The work is already on a fresh branch off main (`aura/postgres-phase-5-owed-reports-rus199`). I ship with `git_ship` and report the PR to COO2.
