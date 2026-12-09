# The stores copied to Postgres

What each Phase 5 store copies (`postgres-migration.md`, section 7.1),
and the `keyed_rows` codes its tables are stored under (section 2.2).

This file is merged by union (the repo's `.gitattributes`), so two
branches that each add a store merge cleanly in either order. Add your
store's row to the code table and its entry to the list, and change no
other line: a union keeps both sides of a line both branches changed.

## Adding a store

A store lives in its own module and adds lines only to lists merged by
union, so stores built in parallel never conflict, and the merge queue
settles any conflict in those lists itself:

1. **Codes.** Take codes no line of
   `repos/aura-db/crates/aura-db/src/codes.rs` has and add one
   `(code, "name"),` line per table there. A code never moves once it
   lands; ranges needn't be contiguous, only unique.
2. **The module.** Add
   `repos/aura-harness/crates/store/aura-store-shadow/src/domains/stores/<store>.rs`
   (or a `<store>/` folder). It declares each table as
   `pub const NAME: Table = Table::new(code, "name");`, its domain
   (`impl Domain`, which only reads), and
   `pub const STORE: Store = Store { name, tables, open }`, whose `open`
   builds the domain from the `Opening` every store gets: the local
   store, the data dir, the cloud home, whether it is a secondary, and
   the traces' record-row hook. A store that needs more adds a field to
   `Opening`, a change to the shared code.
3. **The list.** In `domains/stores/mod.rs`, a `// <codes>: <store>`
   comment and `pub mod <store>;` above `ALL`, and `&<store>::STORE,` in
   `ALL`. The app opens every store listed there in code order; nothing
   in `aura-app` changes.
4. **The live tests.** `tests/it/stores/<store>.rs`, and a `// <store>`
   comment and `mod <store>;` in `tests/it/stores/mod.rs`.
5. **This file.** A row in the code table and an entry in the list.
6. **Dependencies** go under the store's comment in `aura-store-shadow`'s
   `Cargo.toml` (not merged by union: TOML can't hold a key twice).

`aura-store-shadow`'s tests check that every store's tables are in
`aura_db::ASSIGNED` with the same code and name, that no two stores
share a code, a table or a name, and that each store opens to the domain
it declares.

## Codes

| Codes | Store | Tables |
|---|---|---|
| 1-5 | Registry, agent settings | `agents`, `projects`, `registry_meta`, `runtime_capabilities`, `user_tool_defaults` |
| 6 | Memories | `memories` |
| 7-9 | Channels | `channels`, `channel_members`, `channel_posts` |
| 10-12 | Workflows | `workflows`, `workflow_runs`, `workflow_run_events` |
| 13-14 | Process history, approvals | `process_history`, `approval_rules` |
| 15 | Owed reports | `owed_reports` |
| 16-17 | Integrations | `integrations`, `integration_secrets` |
| 18-19 | Gate's learning data | `gate_attempts`, `gate_replay_criteria` |
| 20-21 | Sessions | `sessions`, `chat_notes` |
| 22 | File checkpoints | `file_checkpoints` |
| 25-27 | Cloud state | `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` |
| 28-29 | Secrets vault | `vault_entries`, `vault_audit` |
| 30 | Spend ledgers | `integration_spend` |
| 40-41 | Merge queue | `merge_queues`, `merge_history` |
| 42 | Release feed | `release_feed` |
| 43-44 | Notes | `note_entities`, `note_chat_archive` |
| 110-112 | Traces | `trace_runs`, `trace_steps`, `trace_index` |

## What each store copies

- **Registry** (1-3: `agents`, `projects`, `registry_meta`). Copied and verified.

- **Agent settings** (4-5: `runtime_capabilities`, `user_tool_defaults`). Copied and verified, each family's rows as stored.

- **Memories** (6: `memories`). Copied and verified: each row of `agent_memories` (#201) as stored, keyed by agent id and memory id, and each agent's import sources under its agent id and 16 `0xFF` bytes. The family is the fold of each agent's record, so the record's copy holds the same memories; it is copied as well because it is what the app reads. A removed memory leaves the copy at the next pass. The node's `memory_*` families are Phase 6's (section 5).

- **Channels** (7-9: `channels`, `channel_members`, `channel_posts`). Copied and verified, each family's rows as stored; each pass lists every post and sends only the new ones. `channels` holds the slugs, legacy project links, seen marks and post summaries too, and `channel_members` the reverse index.

- **Workflows** (10-12: `workflows`, `workflow_runs`, `workflow_run_events`). Copied and verified, each family's rows as stored; a run sends its changed summary and new events. `workflows` holds the versions, schedules and webhooks too, and `workflow_runs` the run index. A row over 8 MB (one `blobs` chunk, section 2.4) fails the pass until `blobs` is built; run events hold summaries, so none comes near it.

- **Process history and approval rules** (13-14: `process_history`, `approval_rules`). Copied and verified from the data dir's `process_history.json` (a row per finished process, keyed by start time and row id) and `approvals.json` (one row, the file as stored, so no project folder is in the clear).

- **Owed reports** (15: `owed_reports`). Copied and verified: each entry of `D/inbox-owed.json`'s `owed` list, keyed `<agent hex>/<id>`, as compact JSON; an answered report leaves the copy at the next pass. The file's pending inbox (queued work, undelivered mail, running turns, threads, parked agents, flows) is Phase 6's. A file that doesn't parse fails the pass rather than delete the copy's rows.

- **Integrations** (16-17: `integrations`, `integration_secrets`). Copied and verified: each integration's `config.json` entry; and `secrets.sealed` as one `integration_secrets` row of its sealed bytes as stored, never opened, so no plaintext key reaches the sync or verify (a file that isn't sealed fails the pass). Per-integration key rows come back with the per-org data key, which re-seals the file anyway. Sign-in tokens stay in the keychain or vault (D9).

- **Gate's learning data** (18-19: `gate_attempts`, `gate_replay_criteria`). Copied and verified: each complete line of `gate/attempts.jsonl` by its line number, as stored (a last line without its newline waits for the next pass); each entry of `gate/replay_criteria.json` by its key, as compact JSON. A criteria file that doesn't parse fails the pass rather than delete the copy's rows.

- **Sessions and chat notes** (20-21: `sessions`, `chat_notes`, and their large values in `blobs`). Copied and verified, each file under `sessions/` a row; over 64 KiB in 8 MB chunks in `blobs`, over 50 MB a file named by hash.

- **File checkpoints** (22: `file_checkpoints`). Copied and verified: each turn manifest `checkpoints/<agent>/turns/<ms>.json` by agent id and start (ms), as stored; the copies of edited files under `blobs/` stay files (D7). A manifest that can't be read fails the pass rather than delete the copy's rows.

- **Cloud state** (25-27: `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches`). Copied and verified, from the hub's `AURA_HOME/cloud`: each entry of `placements.json` and `snapshots.json` by `<field>/<entry>` (`agents/<hex>`, `records/<key>`; a field that isn't an object, `install`, by its name), as compact JSON; each agent's `at-sleep.json` by its agent id, as stored. An index file that doesn't parse fails the pass rather than delete the copy's rows; a saved patch over 50 MiB stays a file only (D8). Git bundles, recovery patches, build logs and the cloud build stay files (D7).

- **Secrets vault** (28-29: `vault_entries`, `vault_audit`). Copied and verified, each row of the `vault` and `vault_audit` families as stored (`docs/render-network-and-vault.md`, section 4). `val/` rows are still sealed under the vault key, which never leaves the device: its `vk/` rows are skipped before they are read (D7). So the copy opens only on the device that wrote it, and a `rekey` there makes every older copy, backups included, unreadable. A deleted entry leaves the copy at the next pass; audit rows past 90 days leave the local store and then the copy. Reads stay local.

- **Spend ledgers** (30: `integration_spend`). Copied and verified: each job in `integrations/render-network-ledger.json` by `render-network/<job id>`, as compact JSON, so the month's spending limit can follow the user once primary mode covers keyed stores. A ledger that doesn't parse fails the pass rather than delete the copy's rows.

- **Merge queue** (40-41: `merge_queues`, `merge_history`). Copied and verified; the queue runs from its files under its file locks as before; in Phase 5 it is only copied and verified: its file locks stay, and a row lock is a separate change, opt-in behind its own setting, once primary has run cleanly for a while.

- **Release feed** (42: `release_feed`). Copied and verified: each record row of the `release_feed` family (`c/{sha}`, `docs/release-feed.md`), keyed as stored, its body the opened record JSON. The time, kind and due index rows are skipped before they are read: the records rebuild them. A record is keyed by its merge commit, so a pass that runs again sends nothing, and a reclassified record replaces its one row. A record that doesn't open fails the pass rather than delete the copy's rows. Reads stay local.

- **Notes** (43-44: `note_entities`, `note_chat_archive`). Copied and verified: each row of `note_entities` (`e/{kind}/{canonical}`, `docs/notes.md`) and each chat row of `note_chat_archive` (`c/{root}:{path}\0{chat_id}`), keyed as stored, their bodies the opened JSON. The archive's `i/` id rows are skipped before they are read: the chat rows rebuild them. A moved note's chats change keys, so the next pass deletes the old rows and sends the new. The notes themselves are files and are not copied; they travel through sync. Reads stay local.

- **Traces** (110-112: `trace_runs`, `trace_steps`, `trace_index`). Copied and verified, each family's rows as stored, with two changes (D6): a run that started more than 90 days ago leaves the copy (the local store keeps it), and a record row that is exactly what its record entry derives to is copied as a reference to that entry.
