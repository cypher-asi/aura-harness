---
name: 'Postgres Phase 5: copy channels'
overview: Copy the channels store (channels, members, posts) to Postgres as keyed rows through a new self-contained `Channels` domain in `aura-store-shadow`, registered with one line in `db_shadow::domains()` so the background sync, `aura db verify` and primary's check all include it.
created_at: 2026-11-30T03:48:05Z
author: ff9c496fccc34ed7493245fdd2f3606ed591b3b69b668f2bb359e4c55a1fe6f3
model: claude/claude-opus-5-5
machine: aura-rus197-ff9c
todos:
- id: branch
  content: git_start_task for the channels copy; check for RUS205's reply
  status: pending
- id: codes
  content: Add Table::Channels 7, ChannelMembers 8, ChannelPosts 9 in aura-db rows.rs
  status: pending
- id: domain
  content: Write domains/channels/mod.rs (Channels domain) and export it
  status: pending
- id: register
  content: Add the one registration line in db_shadow::domains()
  status: pending
- id: unit-tests
  content: Unit tests in domains/channels/tests.rs
  status: pending
- id: live-tests
  content: 'Live tests in tests/it/channels.rs: first copy, resume, verify clean/mismatch, sealed'
  status: pending
- id: docs
  content: Update postgres-migration.md, configuration.md and both changelog.d entries
  status: pending
- id: checks
  content: fmt, clippy, tests, live tests on docker postgres:17, file size check
  status: pending
- id: ship
  content: git_ship and report the PR to COO2
  status: pending
---

# Postgres Phase 5: copy channels

Copy the channels store (channels, members, posts) to Postgres as keyed rows through a new self-contained `Channels` domain in `aura-store-shadow`, registered with one line in `db_shadow::domains()` so the background sync, `aura db verify` and primary's check all include it.

## Todos

- [ ] git_start_task for the channels copy; check for RUS205's reply
- [ ] Add Table::Channels 7, ChannelMembers 8, ChannelPosts 9 in aura-db rows.rs
- [ ] Write domains/channels/mod.rs (Channels domain) and export it
- [ ] Add the one registration line in db_shadow::domains()
- [ ] Unit tests in domains/channels/tests.rs
- [ ] Live tests in tests/it/channels.rs: first copy, resume, verify clean/mismatch, sealed
- [ ] Update postgres-migration.md, configuration.md and both changelog.d entries
- [ ] fmt, clippy, tests, live tests on docker postgres:17, file size check
- [ ] git_ship and report the PR to COO2

<!-- end of generated header: edit below -->

## Context

Phase 5 copies each local store besides the record to Postgres, one per PR, as rows of the shared `keyed_rows` table (#294, `0ac21809`; `docs/postgres-migration.md` section 7.1). A store is a `Domain` of `aura-store-shadow` that lists its local rows as plain bodies under their keys; RUS205's shared code (`domains/sync.rs`, `domains/verify.rs`) seals each body, digests it with the store's keyed BLAKE3, sends only rows whose digest differs, deletes rows gone locally, one transaction per store, and verifies by opening every copied row. The latest store to land, Gate's learning data (`0e513516`), is the model: its own module, `Table` codes in `aura-db`, one registration line, docs and changelogs, no migration.

The channels live in three sealed RocksDB families (`cf::CHANNELS`, `cf::CHANNEL_MEMBERS`, `cf::CHANNEL_POSTS` in `aura-store-db/src/lib.rs`). RUS205's shared `RocksStore::family_values` already lists a family's rows with values opened, without a snapshot, so it works on the secondary that `aura db verify` opens.

## Coordination with RUS205

RUS205 has an unmerged branch, `origin/aura/postgres-channels-copy-rus205` (stacked on its memories branch), that adds channels by reshaping `families.rs` into family groups. COO2 assigned channels to me and said not to change RUS205's shared code, so I have asked RUS205 to drop CHANNELS from its stack. The default, if no answer arrives before shipping, is to build it as planned here and keep RUS205's reserved codes, so the two can never disagree on what a stored `kind` means: Channels 7, ChannelMembers 8, ChannelPosts 9 (memories keep 6, workflows 10 to 12). If RUS205 answers that its own PR lands instead, I stand down and only add the missing tests on top of it.

## The table codes

In `repos/aura-db/crates/aura-db/src/rows.rs`, add `Table::Channels` (7, `channels`), `Table::ChannelMembers` (8, `channel_members`) and `Table::ChannelPosts` (9, `channel_posts`). Put them in `ALL` in code order, between `UserToolDefaults` and `GateAttempts`, and make the reserved comment say only 6 and 10 to 12 are still in flight. The existing unit test already checks that codes and names are unique and in order. No migration is needed: `keyed_rows` (0003) takes any kind. If one were ever needed, it would be the next numbered file, `0004_<what>.sql`, per #294.

## The Channels domain

A new module `repos/aura-harness/crates/store/aura-store-shadow/src/domains/channels/mod.rs`, with its tests in `channels/tests.rs`, holds `pub struct Channels { store: Arc<RocksStore> }` with `Channels::new(store)`. It implements `Domain` with name `channels` and tables `[Channels, ChannelMembers, ChannelPosts]`. Its `rows()` reads each family through `family_values` and keys each row as stored:

- `channels`: `c/{id}` channel records, `s/{slug}` slugs, `p/{channel}/{project}` project links, and the `l/` seen marks and `h/` post summaries.
- `channel_members`: `m/{channel}/` plus the agent id, and the reverse index `a/` plus the agent id.
- `channel_posts`: `{channel}/{at_ms:020}/{seq:010}`, so key order is post order.

Copying rows as stored makes the copy the import: nothing is decoded, so a row the app can't parse still goes. The module doc covers the invariants. It only reads. Families are read one after another without a snapshot, so a write landing between them is caught on the next pass, and a copy that is behind still verifies clean. A family that can't be read fails the listing, so the pass fails and nothing is deleted. Every pass lists every post, as RUS205's design did.

Exports are one line each: `mod channels; pub use channels::Channels;` in `domains/mod.rs`, and `Channels` in the `pub use domains::{...}` of `aura-store-shadow/src/lib.rs`.

## Registration

There is one line in `domains()` of `repos/aura-harness/crates/surface/aura-app/src/db_shadow/mod.rs`: `Arc::new(aura_store_shadow::Channels::new(Arc::clone(store))),`. It goes before Gate, in section 7.1's order. `domains()` feeds the background sync in every mode that syncs (shadow, read, primary), primary's check and repair, and `aura db verify` (`db_verify.rs` calls it with `secondary = true`). `family_values` needs no secondary variant. If this line conflicts with another store's, keep both.

## Tests

Unit tests in `channels/tests.rs` use a tempdir sealed store and `ChannelStore`:

- Each family's rows land in their table, keyed as stored, with opened JSON bodies.
- A new post adds exactly one `channel_posts` row.
- A removed member's rows disappear from the listing.
- A RocksDB secondary lists the same rows as the primary.

Live tests go in `tests/it/channels.rs`, with a `mod channels;` line in `tests/it/main.rs`. They use throwaway schemas through `crate::pg::TestDb` and return early without `AURA_DB_TEST_URL`:

- **First copy:** every row is sent once. A second pass sends nothing. A new post sends one row, and a removed member is deleted from the copy.
- **Resume without repeats:** rows deleted from the copy, standing in for an interrupted earlier copy, are sent again, and only those. A partial copy followed by new channels sends only the new rows.
- **Verify clean:** the copy matches after a pass, is behind (and still clean) after a new post, and matches again after the next pass.
- **Verify mismatch:** a tampered post body is `Bad`, with `first_bad` starting `channel_posts/`. `primary_check` refuses, and `repair_domains` resends exactly that row.
- **Sealed columns:** bodies don't contain the post text or channel title markers, each digest is `cipher.digest(plain)`, and the kinds are 7, 8 and 9.

## Docs and changelogs

- In `docs/postgres-migration.md`, add channels to the status line, the kind code list and the 7.1 table, and drop it from "the order of the rest".
- In `docs/configuration.md`, add channels to the "so far" list.
- Add new changelog files named after my branch in `repos/aura-db/changelog.d/` (the table codes) and `repos/aura-harness/changelog.d/` (the copy; the default stays `off`; nothing is copied down or deleted locally).

## Checks and shipping

From `repos/aura-harness`, run:

- `cargo fmt`
- `cargo clippy -p aura-store-shadow -p aura-app --all-targets -- -D warnings`
- `cargo test -p aura-store-shadow`
- `cargo test -p aura-app db_shadow`

From `repos/aura-db`, run `cargo test`. Run the live suites against a throwaway `postgres:17` started with docker, with `AURA_DB_TEST_URL` set: `cargo test -p aura-store-shadow --test it channels::`. Also run `bash scripts/check_file_size.sh`, which keeps every file under 500 lines. No dependency changes, so no hakari run. Ship with `git_ship` and report the PR to COO2.
