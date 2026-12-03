---
name: Vault V1, then the next phases in the doc's order
overview: 'Build the doc''s phases in order, one merge-queue landing each, starting with V1: the new `aura-store-vault` crate (sealed entries under a vault key, policy, audit, rekey, limits) on two new column families, with the 8 open decisions recorded in the design doc.'
created_at: 2026-12-02T19:12:22Z
author: fe8599af75372b7826d747deb49c2d6d2b9f21fe6c70dc839d4a97405ae5cf23
model: claude/claude-opus-5-5
machine: aura-rus232-fe85
todos:
- id: branch
  content: git_start_task for V1 (vault store crate)
  status: pending
- id: db-families
  content: Add vault and vault_audit families to aura-store-db lists; make sync_writes pub
  status: pending
- id: access-move
  content: Move Access to aura-core-types and re-export it from aura-engine-integrations
  status: pending
- id: crate
  content: 'Create aura-store-vault: name, value, entry, policy, rows, keyring, seal, audit, error, vault ops'
  status: pending
- id: tests
  content: Unit and tests/it integration tests (round trips, tamper, atomicity, no value in rows, audit, rekey, fallback)
  status: pending
- id: docs
  content: Record the 8 decisions and V1 status in the design doc; add the crate to architecture.md; changelog entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests, file-size check; hakari
  status: pending
- id: ship-v1
  content: git_ship V1 and confirm it lands on main
  status: pending
- id: next-phases
  content: Continue with V2, V3, V4 and later phases in doc order, one ship per step
  status: pending
---

# Vault V1, then the next phases in the doc's order

Build the doc's phases in order, one merge-queue landing each, starting with V1: the new `aura-store-vault` crate (sealed entries under a vault key, policy, audit, rekey, limits) on two new column families, with the 8 open decisions recorded in the design doc.

## Todos

- [ ] git_start_task for V1 (vault store crate)
- [ ] Add vault and vault_audit families to aura-store-db lists; make sync_writes pub
- [ ] Move Access to aura-core-types and re-export it from aura-engine-integrations
- [ ] Create aura-store-vault: name, value, entry, policy, rows, keyring, seal, audit, error, vault ops
- [ ] Unit and tests/it integration tests (round trips, tamper, atomicity, no value in rows, audit, rekey, fallback)
- [ ] Record the 8 decisions and V1 status in the design doc; add the crate to architecture.md; changelog entry
- [ ] fmt, clippy -D warnings, tests, file-size check; hakari
- [ ] git_ship V1 and confirm it lands on main
- [ ] Continue with V2, V3, V4 and later phases in doc order, one ship per step

<!-- end of generated header: edit below -->

## Where things stand

R1 is on main (merge 4fafe154): the `render-network` integration, its token, tools, limits, ledger and watchdog, all behind the `RenderApi` seam. The shipped backend is `UnpublishedApi`, which can make no call. The user now has a token, but Render still publishes no API reference: no base URL, endpoints or response shapes. So a real HTTP client can't be written without guessing endpoints, and the doc forbids guessing and forbids the private `render-api.x.io`. That stays the one Render blocker. Everything else in section 5 can go ahead.

The doc's phase table lists, in order: V1, V2, V3, V4, C1, C2, then R2, R3, R4 and X. V1 has no prerequisites, so it comes first. After it lands, each later phase gets its own branch (`git_start_task`), its own changelog entry and its own `git_ship`. Each one waits until the previous one has merged. The likely next ones are V2 (integrations move into the vault), V3 (the Postgres shadow domain) and V4 (the VAULT view). R3 (the render agent's docs and skills, plus assisted mode) needs no Render API and may come early if the vault steps stall.

## The open decisions, recorded in the doc

Section 7 of `docs/render-network-and-vault.md` gets a "Chosen" line under each decision, dated, saying it is the default and can be changed:

1. API access: take the recommendation. Request access and never reverse-engineer the private API. The token exists, but the reference is still missing, so `UnpublishedApi` stays.
2. Sign in with a scoped token only. This is already how R1 works.
3. A new vault crate that takes over the integration keys (V1 to V2).
4. Local agents only first. R4 waits for C1 and C2.
5. The listed default limits. R1 already ships them.
6. Agents never see secrets, and phase X is not built.
7. Keep the audit log for 90 days, locally and in the copy.
8. Copy the spend ledger to Postgres, as code 30, in V3.

The status paragraph at the top also changes: R1 is done behind the seam, V1 is built, and the blocker is named.

## V1: the `aura-store-vault` crate

The new crate is `crates/store/aura-store-vault`. It is added to the workspace members and to the store row in `docs/architecture.md`. It depends on `aura-store-db`, `aura-core-types`, `rocksdb`, `serde`, `serde_json`, `thiserror`, `zeroize`, `blake3` and `tracing`. All of them are already workspace dependencies, so no new crate is pulled in. `workspace-hack` is added by hand or with `cargo hakari`. Nothing in the app uses the vault yet; V2 wires it in.

### Changes outside the new crate

- `aura-store-db`: add `cf::VAULT` (`vault`) and `cf::VAULT_AUDIT` (`vault_audit`) to `lib.rs`, to `EXPECTED_COLUMN_FAMILIES` in `rocks_store/open.rs` (the count becomes 29), and to `ALL_CFS` and `SEALED_VALUE_CFS` in `migrate.rs`. Make `RocksStore::sync_writes` `pub` so the vault writes as durably as the store does.
- `aura-core-types`: `Access` (`AllAgents` / `Only { agents, channels }`, with `allows` and `describe`) moves here from `aura-engine-integrations/src/settings.rs` into a new `access.rs`. `settings.rs` re-exports it, so no caller changes. The doc planned this move for V2; the vault's policy needs the type now.

### Modules

Each module stays under 500 lines.

- `name.rs`: the `EntryName` newtype, checked against `[a-z0-9._-]{1,128}`, with `EntryName::integration(id)` for `integration.<id>`.
- `value.rs`: `SecretValue` (`ApiKey`, `UsernamePassword`, `Token { value, expires_at_ms }`, `Generic`), all `Zeroizing`, with `SecretKind`. `Debug` and `Display` print `…`, there is no `Serialize`, and the 8 KiB limit on the value's bytes is checked here.
- `entry.rs`: `EntryMeta` (name, kind, label, policy, cloud delivery, version, 8-hex fingerprint, created, updated, rotated and last-used times, expiry), `NewMeta`, `CloudDelivery` (`Never` by default, `HostBound { env, hosts }`, `Proxy`), and `EntryStatus` (ok, expiring within 7 days, expired).
- `policy.rs`: `Policy { integrations: Vec<String>, access: Access }`, which by default allows only the owning integration. Also `Principal` (`User`, `Hub`, `Integration { id, agent, channel }`) and `UseContext`.
- `rows.rs`: a small `Rows` backend trait (get, prefix scan, atomic `Batch` of puts and deletes, digest). `RocksRows` seals every value with the store's `SealCipher` and commits one `WriteBatch`. `MemoryRows` keeps everything in memory for a store opened without a key, and can be told to fail its next write so tests can check atomicity.
- `keyring.rs`: the vault key (VK), stored as `vk/<version:020>`. It is made on first use with `SealCipher::generate_key` and loaded as the highest version.
- `seal.rs`: seals the value under the VK. The sealed plaintext holds `{ name, version, kind, value }`. Opening checks all three against the meta row, so a swapped or rolled-back row gives `VaultError::Tampered` and its value is never used.
- `audit.rs`: `AuditEvent { seq, ms, action, name, principal, outcome, fingerprint, count }`, keyed by big-endian `u64` seq. `use` events are merged into one row per entry, principal and minute, tracked in memory. Rows older than 90 days are pruned. `AuditFilter` picks events by entry name and limit.
- `vault/mod.rs` plus one file per concern (`write.rs`, `read.rs`, `rekey.rs`): the `Vault` type and its operations, described below.
- `error.rs`: `VaultError` (`thiserror`). Each variant names the entry and never holds a value.

### What the vault does

`Vault::open(&RocksStore, Arc<dyn Clock>)` uses `RocksRows` when the store is sealed. When it isn't, it logs a WARN and falls back to `MemoryRows`, so the hub never writes a vault row in plain text. `Vault::in_memory` gives the same fallback directly. The API is blocking; V2's callers will run it in `spawn_blocking`. The crate docs say so and list the invariants.

- `put(name, value, NewMeta, by)` creates an entry and fails if it already exists.
- `rotate(name, value, by)` raises the version by one.
- `update(name, NewMeta, by)` changes the label, policy, cloud delivery or expiry.
- `delete(name, by)` removes the entry.
- `use_secret(name, &UseContext)` checks the policy's integrations and access. A refusal is audited as `deny` and returns `Denied`.
- `reveal(name, RevealGrant)` works only with a grant built from the typed name, and only when that name matches.
- `list()` and `audit(filter)` read entries and events.
- `rekey(by)` re-seals every value under a new VK and deletes the old `vk/` row, all in one batch.
- `prune_audit()` deletes old audit rows. It runs at open and can be called once a day.

Only `User` and `Hub` may write. Create, rotate and delete each write the meta row, the value row and the audit row in a single batch, under one write lock. The entry limit is 1,000.

## Tests

Unit tests sit next to their modules. Integration tests go in `tests/it/` (`main.rs`, `store.rs`, `sealing.rs`), using `tempfile` stores and a fixed clock, with no sleeps.

- Every `SecretValue` kind survives a round trip through the vault, and meta and audit rows survive a serde round trip.
- Names and sizes at their limits are accepted, and one past is refused. The 1,001st entry is refused.
- A value row copied over another entry's, or an old version written back after a rotation, is refused as `Tampered`.
- A failed batch, injected through `MemoryRows`, leaves no meta, value or audit row behind.
- With a known value stored, no raw meta row and no audit row holds its bytes, and neither do `Debug` output or error messages. Every raw RocksDB value in both families carries the seal magic.
- `use` events within one minute merge into one row with a count. Rows older than 90 days are pruned.
- Policy: another integration, an agent that isn't allowed and an `Integration` principal trying to write are each refused and audited as `deny`.
- After `rekey`, values still open, there is exactly one `vk/` row, and a value row saved from before the rekey no longer opens.
- An unsealed store falls back to memory and writes no row to RocksDB.
- The `aura-store-db` family lists include both families, and `Access` behaves the same from its new home.

Before shipping, I run `cargo fmt`, `cargo clippy -p aura-store-vault -p aura-store-db -p aura-core-types -p aura-engine-integrations --all-targets -- -D warnings`, `cargo test` for those crates, and `bash scripts/check_file_size.sh`. The changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`.

## What could go wrong

- If `cargo-hakari` can't be installed, I add the `workspace-hack` line by hand; since no new external crate or feature comes in, `hakari generate` should have nothing to change. If CI disagrees, I fix it on the same branch and ship again.
- Adding column families means existing stores gain them on open (`create_missing_column_families`). The seal migration copies them as already sealed, which `seal_migration` tests cover.
