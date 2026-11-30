---
name: 'Postgres Phase 5: merge queue copy'
overview: Copy each known repo's merge queue file and its full history to Postgres as sealed keyed rows, as a new aura-store-shadow Domain, register it in the app's domain list so every syncing mode and `aura db verify` include it, and leave the queue's files and locks exactly as they run today.
created_at: 2026-11-30T03:36:08Z
author: e5d40dfeea33e3aa5a8726926baa3517f464426665244253cdcc37d0499cb385
model: claude/claude-opus-5-5
machine: aura-rus207-e5d4
todos:
- id: branch
  content: git_start_task postgres-merge-queue-copy; check for a reply from RUS205 on table codes
  status: pending
- id: table
  content: Add Table::MergeQueues and Table::MergeHistory (codes 40/41 or RUS205's) in aura-db rows.rs plus aura-db changelog
  status: pending
- id: repos
  content: 'domains/merge_queue/repos.rs: find repos'' common dirs from registry folders, no git process'
  status: pending
- id: files
  content: 'domains/merge_queue/files.rs: read queue file and history up to its mark, read-only, size-capped'
  status: pending
- id: domain
  content: 'domains/merge_queue/mod.rs: MergeQueues Domain, keys, exports in domains/mod.rs and lib.rs; deps + hakari'
  status: pending
- id: unit-tests
  content: Unit tests for resolution, mark handling, fallback and keys
  status: pending
- id: register
  content: Register MergeQueues in aura-app db_shadow::domains() (one line + import)
  status: pending
- id: live-tests
  content: 'Live tests in tests/it/merge_queue.rs: first copy, resume, behind, mismatch and repair, read-only'
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md and harness changelog fragment
  status: pending
- id: check-ship
  content: fmt, clippy, tests, file size check; git_ship and report PR to COO2
  status: pending
---

# Postgres Phase 5: merge queue copy

Copy each known repo's merge queue file and its full history to Postgres as sealed keyed rows, as a new aura-store-shadow Domain, register it in the app's domain list so every syncing mode and `aura db verify` include it, and leave the queue's files and locks exactly as they run today.

## Todos

- [ ] git_start_task postgres-merge-queue-copy; check for a reply from RUS205 on table codes
- [ ] Add Table::MergeQueues and Table::MergeHistory (codes 40/41 or RUS205's) in aura-db rows.rs plus aura-db changelog
- [ ] domains/merge_queue/repos.rs: find repos' common dirs from registry folders, no git process
- [ ] domains/merge_queue/files.rs: read queue file and history up to its mark, read-only, size-capped
- [ ] domains/merge_queue/mod.rs: MergeQueues Domain, keys, exports in domains/mod.rs and lib.rs; deps + hakari
- [ ] Unit tests for resolution, mark handling, fallback and keys
- [ ] Register MergeQueues in aura-app db_shadow::domains() (one line + import)
- [ ] Live tests in tests/it/merge_queue.rs: first copy, resume, behind, mismatch and repair, read-only
- [ ] Update postgres-migration.md, configuration.md and harness changelog fragment
- [ ] fmt, clippy, tests, file size check; git_ship and report PR to COO2

<!-- end of generated header: edit below -->

## Where this fits

Phase 5 copies each local store to Postgres as a `Domain` of `aura-store-shadow` (#294, `0ac21809`; the settings PR `0582c79e` followed it). The shared code by RUS205 already does everything generic. It finds changed rows by keyed BLAKE3 digest, seals and upserts them, deletes rows gone locally (one transaction per store), runs a repair pass that opens every row, and handles `verify_domains` and the primary check. A new store only lists its local rows as `LocalRow { table, key, plain }` and adds itself to `aura-app`'s `db_shadow::domains()`. That one list feeds the sync in shadow, read and primary modes, and `aura db verify`. I will not touch the shared sync, verify or primary code.

The merge queue is store 14, and the last. Its state is `<git common dir>/aura/merge-queue.json`, and its history is `merge-history.jsonl` next to it. Both live under file locks shared by worktrees, in `aura-exec-merge-queue`. The doc says that in Phase 5 the queue is only copied and verified: its file locks stay, and nothing about how it runs changes. Nothing is copied down and nothing local is deleted. The default mode stays `off`.

## What gets copied

There are two keyed-row tables, each body taken byte for byte from disk, the way the settings store copies its families:

- **`merge_queues`**: one row per repo. The key is a 16-byte BLAKE3 of the canonical common git dir, so no local path sits in the clear `row_key` column. The body is `merge-queue.json` as stored, including its live entries.
- **`merge_history`**: one row per committed line of `merge-history.jsonl`. The key is the repo key followed by the line's index as a big-endian `u64`, so the rows sort in history order. The body is the line as stored. The history is append-only, so each pass sends only new lines. An interrupted pass rolls back whole, and the next one sends only what is still missing.

I won't add a separate `merge_queue_entries` table. The live entries are inside the queue file's row, and splitting them out would mean re-encoding them instead of copying them as stored. The docs will say so.

**Table codes.** The variants go in `aura_db::Table` in `repos/aura-db/crates/aura-db/src/rows.rs`: `MergeQueues` (`merge_queues`) and `MergeHistory` (`merge_history`). They need the enum, `ALL`, `code` and `name` lines, plus an aura-db changelog fragment. Other stores are adding codes in parallel (memories takes 6), so I asked RUS205 which codes to use. If RUS205 hasn't answered by build time, the default is **40 and 41**, which can't collide with the sequential codes; I'll switch to RUS205's codes if it gives others. No migration is needed, because `keyed_rows.kind` only checks `kind > 0`. If one ever were needed, it would be `0004_<name>.sql`, following #294.

## Reading the queue without touching it

The domain goes in `aura-store-shadow`, because that is where the live-test harness (`tests/it/pg.rs`) lives. The store layer cannot depend on `aura-exec-merge-queue`, which is in the exec layer (`tests/it/layer_boundary.rs`). So the domain reads the two files by name and only needs one field of the queue file: `history.bytes`, the `HistoryMark`. It is laid out as a module directory, `crates/store/aura-store-shadow/src/domains/merge_queue/`:

- `mod.rs` holds `MergeQueues { store, secondary }`, with `MergeQueues::new(store, secondary)`, name `merge-queue`, and tables `[MergeQueues, MergeHistory]`. Its `rows()` loads the registry (`AgentStore::load`, or `load_latest` when opened as a secondary for verify, as `Registry` does), finds the repos, and lists each one's rows.
- `repos.rs` finds the repos. It takes every project's `folder` and every agent's `folder`, including removed ones since their queues still exist on disk. For each folder it walks up to the first `.git` entry. A directory is the common dir itself. A `gitdir:` file is followed, and that directory's `commondir` is read if it has one. Then it canonicalizes the path and removes duplicates. It runs no git process: it is plain file reads on the blocking pool. A folder outside a repo, or one that is gone, is skipped.
- `files.rs` reads one queue directory. It reads the queue file once; atomic renames mean it is always whole. It reads the history only up to that file's mark, and only whole lines, so a half-written append is never read. This matches what the queue's own readers do, so no lock is needed. If the queue file is missing or unreadable, it takes every whole line of the history instead. It never moves anything aside or writes anything. A size cap on the history read returns an error naming the file. A repo with neither file gives no rows.
- `tests.rs` holds the unit tests.

Exports go in `domains/mod.rs` and `lib.rs`: `pub use merge_queue::MergeQueues`. `blake3` (already a workspace dependency) is added to `aura-store-shadow`, and `aura-exec-merge-queue` as a dev-dependency only, for the format contract test. After that, `cargo hakari generate && cargo hakari manage-deps`.

## Registration

In `crates/surface/aura-app/src/db_shadow/mod.rs`, `domains()` gets one line at the end of the list, `Arc::new(MergeQueues::new(Arc::clone(store), secondary))`, plus the import. `db_verify.rs` already uses `domains(&store, true)`, so `aura db verify` prints a `merge-queue` line with no change there. If this conflicts with another store's line, I keep both.

## Tests

The unit tests (no database) cover:

- Resolving a common dir from a plain `.git` directory, from a worktree's `gitdir:` file with `commondir`, and from a subfolder.
- Skipping a folder that isn't in a repo, and de-duplicating a repo shared by a project and an agent.
- History cut at the mark, a torn tail past the mark ignored, a file shorter than its mark keeping its whole lines, and an unreadable queue file falling back to every whole line.
- Keys that are stable and sort in line order.

The live tests go in `tests/it/merge_queue.rs`, with a `mod merge_queue;` line in `main.rs`, each in a throwaway schema through `TestDb`. They write a real queue with archived history through `aura_exec_merge_queue::QueueStore::update_archiving`, so a change to the file format fails here:

- **First copy:** every row is sent; a second pass sends 0; verify gives `Match`.
- **Resume:** archive more entries, and the next pass sends only the new lines and the changed queue row. Delete one copied history row as admin, and the next pass sends exactly that row. Nothing is repeated.
- **Verify behind:** append local history without syncing, and the store is `Behind` and still clean.
- **Verify mismatch:** corrupt a `merge_history` body as admin. Verify gives `Bad` with `first_bad` starting `merge_history/`, and the primary check refuses. A repair pass puts it right.
- **Read-only:** the queue directory's files and bytes are the same after sync and verify, including when the queue file is corrupt: nothing is moved aside.

## Docs and changelog

- In `docs/postgres-migration.md`, add the two codes to the "As built" paragraph of 2.2, add a merge queue row to the 7.1 table (copied and verified, file locks kept, the queue file one row with its entries), and update the status line.
- In `docs/configuration.md`, add the merge queue to the lists of copied stores.
- Add `repos/aura-harness/changelog.d/<branch>.md` and `repos/aura-db/changelog.d/<branch>.md`.

## Checks and shipping

From `repos/aura-harness`, I'll run `cargo fmt`, `cargo clippy -p aura-store-shadow -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-store-shadow` (and `--test it merge_queue::` with `AURA_DB_TEST_URL` if a local Postgres is reachable), `cargo test -p aura-app db_shadow`, and `bash scripts/check_file_size.sh`. Then `git_ship`.

## One finding to report, not fix

`History::append` cuts the history file back to the queue file's mark. If the queue file is ever moved aside as corrupt, the new queue starts with mark 0, so the next archive would empty `merge-history.jsonl`. That is out of scope ("don't change how it runs"), but the copy in Postgres would keep that history. I'll flag it to COO2.
