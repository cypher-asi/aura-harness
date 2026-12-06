---
name: 'Release feed: land phases 1-3, then the Postgres backup'
overview: Watch RUS554's three release-feed branches through the merge queue, fixing any that fail on their own branch, then add a release_feed store to aura-store-shadow so the feed's records are copied to the Postgres backup idempotently, with tests.
created_at: 2026-12-06T04:48:13Z
author: 785ace455122e11a80bcc511500ce28a43561f61e332688e7fb3ae104a96bc1c
model: claude/claude-opus-5-5
machine: aura-rus585-785a
todos:
- id: watch-queue
  content: 'Watch #727, #731 and phase 3 through the queue; fix and re-ship any that fails on its branch'
  status: pending
- id: local-base
  content: Merge phase 3 into my branch locally so cf::RELEASE_FEED is available
  status: pending
- id: code
  content: Add code 42 release_feed in aura-db codes.rs
  status: pending
- id: store
  content: Add aura-store-shadow release_feed store module with unit tests and list it in ALL
  status: pending
- id: live-tests
  content: Add live tests tests/it/stores/release_feed.rs (idempotent re-run, reclassify, verify)
  status: pending
- id: docs
  content: Update postgres-stores.md, release-feed.md and add changelog entries
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, file-size check and tests (live tests against a docker Postgres)
  status: pending
- id: ship
  content: After all three phases are on main, git_ship the backup and report to COO2
  status: pending
---

# Release feed: land phases 1-3, then the Postgres backup

Watch RUS554's three release-feed branches through the merge queue, fixing any that fail on their own branch, then add a release_feed store to aura-store-shadow so the feed's records are copied to the Postgres backup idempotently, with tests.

## Todos

- [ ] Watch #727, #731 and phase 3 through the queue; fix and re-ship any that fails on its branch
- [ ] Merge phase 3 into my branch locally so cf::RELEASE_FEED is available
- [ ] Add code 42 release_feed in aura-db codes.rs
- [ ] Add aura-store-shadow release_feed store module with unit tests and list it in ALL
- [ ] Add live tests tests/it/stores/release_feed.rs (idempotent re-run, reclassify, verify)
- [ ] Update postgres-stores.md, release-feed.md and add changelog entries
- [ ] Run fmt, clippy -D warnings, file-size check and tests (live tests against a docker Postgres)
- [ ] After all three phases are on main, git_ship the backup and report to COO2

<!-- end of generated header: edit below -->

## Where the three phases stand

None of the three branches is on main yet (checked with `git merge-base --is-ancestor`). Main last moved at 03:41.

- **Phase 1**, PR #727, `aura/release-feed-classify-landings-with-an-l-rus554`. It failed once because `aura-ui/src/events/command.rs` was 501 lines. RUS554 fixed that at 04:10, merged main again at 04:16 and pushed, so it should be queued again. It is 0 commits behind main.
- **Phase 2**, PR #731, `aura/release-feed-classifier-hook-rus554`. It is 9 commits behind main but merges cleanly (`git merge-tree`). It has no failure comment.
- **Phase 3**, `aura/release-feed-backfill-pr-numbers-rus554`. It has no PR yet and is 0 commits behind main. It contains phases 1 and 2.

I checked phase 3's tree, and phase 2 merged with main. Every file the work touches is within 500 lines, and the largest are `command.rs` and `event.rs` at exactly 500. The branches look healthy, so step 1 is mostly waiting.

## Step 1: watching the queue

I'll check every few minutes, without asking the queue to land anything in a particular order:

- `git fetch` and `git merge-base --is-ancestor <branch> origin/main` show whether a branch has landed.
- `gh pr view <n> --json comments` shows any failure comment the queue posts.

If an entry fails, I'll take over that branch, as COO2 asked for this archived agent's work. I'll check it out, merge `origin/main`, and fix the reported problem. Likely problems are a file pushed over 500 lines by another landing, fmt, clippy, or a test. Then I'll run that check locally and re-ship from that branch. The fixed branch's later phases already contain it, so they pick up the fix when I merge it into them.

## Step 2: copying the release feed to Postgres

The other stores are backed up through `aura-store-shadow`'s domain stores. Each store has its own module under `domains/stores/`, which declares tables with codes from `aura_db::ASSIGNED`. The sync sends keyed rows (`put_keyed`): a row is sent only when Postgres lacks its key or holds a different digest of its body. A row gone locally is deleted from the copy. So keying each row by the merge commit means a re-run can't duplicate anything. A second pass sends 0 rows, and a reclassified record replaces its row in place.

What to copy: only the record rows `c/{sha}` of the `release_feed` family, as stored, with their body being the opened record JSON. The index rows (`t/`, `k/`, `p/`) are skipped for two reasons:

- They can be rebuilt entirely from the records.
- Their values are unsealed empty bytes in a family listed in `SEALED_VALUE_CFS`, so `family_values` would fail trying to open them.

The rows come from `RocksStore::family_values_where(cf::RELEASE_FEED, |key| key.starts_with(b"c/"))`, which also works on the secondary that `aura db verify` opens.

Changes:

- `repos/aura-db/crates/aura-db/src/codes.rs`: add `(42, "release_feed"),`. No open branch claims a new code; I checked every remote `aura/*` branch.
- New `repos/aura-harness/crates/store/aura-store-shadow/src/domains/stores/release_feed/mod.rs` will declare:
  - `pub const RELEASE_FEED: Table = Table::new(42, "release_feed")`
  - a `ReleaseFeed` domain whose `rows()` is the filtered family listing
  - `pub const STORE: Store`, whose `open` takes `at.store`
  - module docs covering the key format, why the indexes are skipped, and the failure modes. A value that won't open fails the pass, so nothing is deleted.
- `domains/stores/mod.rs` (merged by union): `// 42: release feed`, `pub mod release_feed;` and `&release_feed::STORE,` in `ALL`.
- Unit tests in `release_feed/tests.rs`, using a sealed temp `RocksStore` written through `ReleaseFeedStore`:
  - Each record is one row keyed `c/{sha}`, and its body decodes to the record.
  - No index rows are listed.
  - An `upsert` that reclassifies a record keeps it as one row with the new body.
  - An empty store has no rows.
  - A secondary lists the same rows.
- Live test `tests/it/stores/release_feed.rs`, plus its `// release feed` and `mod release_feed;` lines in `tests/it/stores/mod.rs`, modelled on `memories.rs`:
  - The first pass sends every record once.
  - A re-run sends and deletes nothing, and the `keyed_rows` count stays the same.
  - A reclassified record is sent once and the count doesn't change.
  - Verify comes back clean, and bodies leave sealed.
- Docs:
  - `docs/postgres-stores.md`: a "42 | Release feed | `release_feed`" row and a "What each store copies" entry.
  - `docs/release-feed.md`: the overview's "Not built yet" line, section 4's storage paragraph and D6 now say the family is copied.
- Changelog entries: `repos/aura-harness/changelog.d/release-feed-land-the-three-phases-then-rus585.md` and `repos/aura-db/changelog.d/release-feed-land-the-three-phases-then-rus585.md`.

Step 2 needs `cf::RELEASE_FEED` from phase 1. To work while the queue runs, I'll merge `origin/aura/release-feed-backfill-pr-numbers-rus554` into my branch locally, build and test there, and commit locally only. I'll call `git_ship` only after all three phases are on main. It pulls main, so the shipped branch adds only the backup.

## Checks

- Run `cargo fmt --all -- --check` in `repos/aura-harness` and `repos/aura-db`.
- Run `cargo clippy -p aura-store-shadow --all-targets -- -D warnings` and `cargo clippy -p aura-db --all-targets -- -D warnings`.
- Run `bash repos/aura-harness/scripts/check_file_size.sh`.
- Run `cargo test -p aura-store-shadow` and `cargo test -p aura-db`.
- The live tests need Postgres. I'll start a throwaway `postgres:16` container with docker and set `AURA_DB_TEST_URL`. If docker can't run it, the live tests return early and I'll say so in the report.

## What will still be missing

PR numbers can't be recovered for two kinds of landing: direct commits to main, and queue merges older than the up to 2000 entries of history the queue keeps. Those records keep `pr: None`. The Dev app's Features page (RUS568) isn't part of this work. The backup copies records only; the indexes are rebuilt from them, not copied.
