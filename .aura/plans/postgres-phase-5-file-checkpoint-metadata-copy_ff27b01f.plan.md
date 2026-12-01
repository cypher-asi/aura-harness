---
name: 'Postgres Phase 5: file checkpoint metadata copy'
overview: Add a file checkpoints Domain to aura-store-shadow that copies each turn manifest under checkpoints/<agent>/turns/ to Postgres as a sealed keyed row, while the file copies under blobs/ stay on disk (D7). Register it in the app's domain list so every syncing mode and `aura db verify` include it.
created_at: 2026-11-30T03:48:07Z
author: e458b677eae531f640687f946a37e8d7abc331e039cc28c8be6c94447e0e95e8
model: claude/claude-opus-5-5
machine: aura-fen6-e458
todos:
- id: branch
  content: git_start_task for the file checkpoints copy
  status: pending
- id: table
  content: Add Table::FileCheckpoints (code per RUS205, default 22) in aura-db rows.rs
  status: pending
- id: domain
  content: Write domains/checkpoints/mod.rs (FileCheckpointMeta) and export it
  status: pending
- id: unit
  content: Unit tests in domains/checkpoints/tests.rs
  status: pending
- id: register
  content: Register the domain in aura-app db_shadow domains()
  status: pending
- id: live
  content: Live tests in tests/it/checkpoints.rs (copy, resume, verify, mismatch, sealed, secondary)
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md, and both changelog.d entries
  status: pending
- id: check
  content: fmt, clippy, tests (live with dev Postgres), file size check
  status: pending
- id: ship
  content: git_ship and report the PR
  status: pending
---

# Postgres Phase 5: file checkpoint metadata copy

Add a file checkpoints Domain to aura-store-shadow that copies each turn manifest under checkpoints/<agent>/turns/ to Postgres as a sealed keyed row, while the file copies under blobs/ stay on disk (D7). Register it in the app's domain list so every syncing mode and `aura db verify` include it.

## Todos

- [ ] git_start_task for the file checkpoints copy
- [ ] Add Table::FileCheckpoints (code per RUS205, default 22) in aura-db rows.rs
- [ ] Write domains/checkpoints/mod.rs (FileCheckpointMeta) and export it
- [ ] Unit tests in domains/checkpoints/tests.rs
- [ ] Register the domain in aura-app db_shadow domains()
- [ ] Live tests in tests/it/checkpoints.rs (copy, resume, verify, mismatch, sealed, secondary)
- [ ] Update postgres-migration.md, configuration.md, and both changelog.d entries
- [ ] fmt, clippy, tests (live with dev Postgres), file size check
- [ ] git_ship and report the PR

<!-- end of generated header: edit below -->

## Context

Phase 5 copies the stores other than the record to Postgres. Each store is a `Domain` of `aura-store-shadow` whose rows become `keyed_rows`. The shared code (RUS205's `domains/sync.rs` and `domains/verify.rs`) handles the rest:

- It digests each row with the store key's BLAKE3, seals the body and upserts only the rows that differ, one transaction per store. An interrupted pass therefore resumes and repeats nothing.
- It deletes copied rows that are gone locally.
- It verifies every row by opening it.

The closest example is `domains/gate/mod.rs` (#0e513516, RUS210), a file-backed domain registered with one line in `aura-app/src/db_shadow/mod.rs`. It needed no migration: a new `aura_db::Table` variant in `keyed_rows` is enough. This store needs no migration either, so #294's naming convention for migrations doesn't come into play.

The terminal's file checkpoints (`aura-app/src/file_checkpoints/mod.rs`) keep the metadata for each turn in `<data_dir>/checkpoints/<agent hex>/turns/<started_ms>.json`. These files are written whole through a `.tmp` file and a rename, and are rewritten when a file is noted, a prompt tx is set or the turn is rewound. The copies of edited files live in `<data_dir>/checkpoints/<agent>/blobs/`. Per D7 the blobs stay files: only the manifests move.

## The domain

The new module is `repos/aura-harness/crates/store/aura-store-shadow/src/domains/checkpoints/mod.rs`, with its unit tests in `tests.rs`. It defines `FileCheckpointMeta`, with `in_data_dir`, `of_store` (the parent of the store's `db`, as in `GateLearning::of_store`, so it also works when `aura db verify` opens the store as a secondary) and `data_dir`.

- `name()` is `"file checkpoints"`, and `tables()` is `[Table::FileCheckpoints]`.
- `rows()` lists `checkpoints/`. Each folder whose name is the canonical lowercase hex of an `AgentId` (`AgentId::from_hex` round-trips through `to_hex`) is an agent's folder. Other entries are skipped.
- Inside an agent's folder, only `turns/` is read. Each entry named `<n>.json`, where `n` is a canonical decimal `u64`, is one row. Its key is the agent's 32 bytes followed by `n` in big-endian, which matches section 2.2's `(org_id, agent_id, checkpoint_id)` and sorts by agent, then time. Its body is the file's bytes exactly as stored. Requiring canonical names prevents two files with the same key (such as `7.json` and `007.json`).
- `.tmp` files, other names and `blobs/` are never read.
- Rows are returned sorted by key.
- If `checkpoints/` or `turns/` is missing, the store has no rows. A manifest that disappears between listing and reading is skipped, since it was deleted mid-pass.
- Any other read error fails the listing, and so does a manifest over `MAX_MANIFEST_BYTES`, which is 50 MiB to match D8's file limit. A failed listing means the pass fails, nothing in the copy is deleted, and the next pass tries again. The read is capped with `take(limit + 1)`, as in the gate module, and kept local to this module so the shared code is untouched.
- Nothing here writes or deletes a local file. The module's docs state its rows, invariants and failure modes, as section 13 of the rules requires.

`domains/mod.rs` gets `mod checkpoints; pub use checkpoints::FileCheckpointMeta;`, and `lib.rs` re-exports it next to `GateLearning`.

## The table code

`repos/aura-db/crates/aura-db/src/rows.rs` gets `Table::FileCheckpoints`, named `file_checkpoints`, added to `ALL` in code order. Codes 1 to 19 are taken by merged and in-flight copies: gate moves to 18 and 19 on RUS210's branch, and 13 to 17 are on RUS205's branches. Sessions and chat notes (store 9) come next.

I have asked RUS205 to confirm the code. Until they answer, the default is **22**, which leaves 20 and 21 for sessions and chat notes. If RUS205 names another code, I'll use theirs. The comment on the gap in `code()` will say which codes the copies in flight hold.

## Registration

There is one line in `domains()` in `repos/aura-harness/crates/surface/aura-app/src/db_shadow/mod.rs`:

```rust
Arc::new(aura_store_shadow::FileCheckpointMeta::of_store(store)),
```

That same list feeds `setup()` in every syncing mode (shadow, read and primary) and `db_verify.rs` through `domains(&store, true)`. So the copy runs in the background on the 30 s domain pass, `aura db verify` prints a line for the store, and primary waits for it to verify. `off` stays the default, and nothing is copied down.

If RUS205's `db_shadow/domains.rs` refactor lands first, the line goes in the new list instead. If the line conflicts in a merge, both sides are kept.

## Tests

Unit tests in `checkpoints/tests.rs` use `tempfile` and cover:

- Rows are keyed by agent and ms, in key order across two agents.
- Bodies match the stored bytes.
- Folders that aren't agents, `.tmp` files, non-canonical names and the `blobs/` folder give no rows.
- A missing `checkpoints/` folder gives no rows.
- A `turns/<n>.json` that is a directory fails the listing.
- A file over the limit fails the listing (through the inner capped reader with a small limit).

The live tests go in `tests/it/checkpoints.rs`, with `mod checkpoints;` added to `tests/it/main.rs`. They run on `TestDb` throwaway schemas and skip without `AURA_DB_TEST_URL`. They mirror `tests/it/gate.rs`:

- **First copy:** every manifest is sent once, and a second pass sends nothing. Rewriting one manifest (marked rewound) sends one row, and a new turn sends one more. The blobs are never counted.
- **Resume:** a pass that fails on an unreadable manifest lands nothing. After the fix, the next pass sends everything. Deleting two rows from the copy makes the next pass resend exactly those two.
- **Verify clean and behind:** after a sync, verify reports a match. A new local turn makes it behind but still clean, and another sync brings it back to a match.
- **Mismatch:** a tampered body shows as bad (first bad starts with `file_checkpoints/`), primary's check refuses with "the file checkpoints copy has 1 bad row(s)", and a repair resends that row.
- **Sealed columns:** bodies and digests don't contain the prompt marker or path text, and digests equal `cipher.digest(plain)`.
- **Secondary:** the store opened as a secondary lists the same rows.

## Docs and changelogs

- In `repos/aura-harness/docs/postgres-migration.md`, section 2.2's "As built" list gains `file_checkpoints` with its code. Section 7.1's table gains a row ("File checkpoint metadata | `file_checkpoints` | copied and verified: each turn manifest by agent and start time, as stored; the copies of edited files stay files (D7)"), and the list of stores still to come drops this one.
- In `repos/aura-harness/docs/configuration.md`, the two "so far" lists add file checkpoint metadata.
- Changelog entries go in `repos/aura-harness/changelog.d/<branch tail>.md` and `repos/aura-db/changelog.d/<branch tail>.md`.

## Build and verification

1. Start with `git_start_task` ("postgres file checkpoints copy").
2. In `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-store-shadow -p aura-app --all-targets -- -D warnings` and `cargo test -p aura-store-shadow`.
3. Run the live tests against `docker compose -f repos/aura-db/dev-postgres/compose.yaml up -d` with `AURA_DB_TEST_URL=postgres://aura:aura@127.0.0.1:5432/aura cargo test -p aura-store-shadow --test it checkpoints::`.
4. In `repos/aura-db`, run fmt, clippy and test.
5. Run `bash repos/aura-harness/scripts/check_file_size.sh`.
6. Ship with `git_ship`, then report the PR to COO2.

No new dependencies are added, so hakari doesn't need regenerating.

## Risks

- The table code could collide with another copy in flight. This is why it is being confirmed with RUS205 before shipping.
- Docs and the registration line are touched by several parallel PRs, so merges there keep both sides.
- A data dir with very many turns lists every manifest each pass. These files are small, and the cost is the same as the other domains.
