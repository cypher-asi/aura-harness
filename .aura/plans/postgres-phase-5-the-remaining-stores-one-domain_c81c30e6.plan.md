---
name: 'Postgres Phase 5: the remaining stores, one domain per PR'
overview: 'Copy each remaining store to Postgres, verify it, and add it to the start-up check of AURA_DB_MODE=primary, one domain per PR. The order is section 7''s: the registry first, then the rest. Every PR keeps `off` as the default, tests only in throwaway schemas, and lets no mode start unless verify passes.'
created_at: 2026-11-30T03:05:57Z
author: f62a6c118e42caf62cf77f4c5d6300b388d5cbada689aa3d0b32c8cabededc07
model: claude/claude-opus-5-5
machine: aura-rus205-f62a
todos:
- id: wait-q615
  content: Confirm q615 (primary mode) landed on main before the first Phase 5 branch
  status: pending
- id: registry
  content: 'PR 1: shared machinery (aura-db rows module and Table enum, Domain trait, keyed digests, per-domain verify lines, primary_check over domains) and the registry domain; ship'
  status: pending
- id: agent-settings
  content: 'PR 2: runtime_capabilities and user_tool_defaults; ship'
  status: pending
- id: memories
  content: 'PR 3: agent_memories; ship'
  status: pending
- id: channels
  content: 'PR 4: channels, channel_members and channel_posts (first append log); ship'
  status: pending
- id: workflows
  content: 'PR 5: workflows, workflow_runs and workflow_run_events; ship'
  status: pending
- id: app-json
  content: 'PR 6: process_history and approval_rules; ship'
  status: pending
- id: owed
  content: 'PR 7: owed_reports; ship'
  status: pending
- id: integrations
  content: 'PR 8: integrations and integration_secrets; ship'
  status: pending
- id: sessions
  content: 'PR 9: sessions and chat notes with blobs; ship'
  status: pending
- id: file-checkpoints
  content: 'PR 10: file_checkpoints metadata; ship'
  status: pending
- id: traces
  content: 'PR 11: trace_runs and trace_steps; ship'
  status: pending
- id: gate
  content: 'PR 12: gate_attempts and replay criteria; ship'
  status: pending
- id: cloud
  content: 'PR 13: cloud placements, snapshots and saved patches; ship'
  status: pending
- id: merge-queue
  content: 'PR 14: merge queue and history, copy and verify only; ship'
  status: pending
- id: report
  content: Report each PR to COO2 and summarize Phase 5
  status: pending
---

# Postgres Phase 5: the remaining stores, one domain per PR

Copy each remaining store to Postgres, verify it, and add it to the start-up check of AURA_DB_MODE=primary, one domain per PR. The order is section 7's: the registry first, then the rest. Every PR keeps `off` as the default, tests only in throwaway schemas, and lets no mode start unless verify passes.

## Todos

- [ ] Confirm q615 (primary mode) landed on main before the first Phase 5 branch
- [ ] PR 1: shared machinery (aura-db rows module and Table enum, Domain trait, keyed digests, per-domain verify lines, primary_check over domains) and the registry domain; ship
- [ ] PR 2: runtime_capabilities and user_tool_defaults; ship
- [ ] PR 3: agent_memories; ship
- [ ] PR 4: channels, channel_members and channel_posts (first append log); ship
- [ ] PR 5: workflows, workflow_runs and workflow_run_events; ship
- [ ] PR 6: process_history and approval_rules; ship
- [ ] PR 7: owed_reports; ship
- [ ] PR 8: integrations and integration_secrets; ship
- [ ] PR 9: sessions and chat notes with blobs; ship
- [ ] PR 10: file_checkpoints metadata; ship
- [ ] PR 11: trace_runs and trace_steps; ship
- [ ] PR 12: gate_attempts and replay criteria; ship
- [ ] PR 13: cloud placements, snapshots and saved patches; ship
- [ ] PR 14: merge queue and history, copy and verify only; ship
- [ ] Report each PR to COO2 and summarize Phase 5

<!-- end of generated header: edit below -->

## Where Phase 4 leaves things

Phase 4 (q611, q614 landed; q615, primary mode, in the queue) made Postgres the record's truth behind `AURA_DB_MODE=primary`. Every other store is still local only. The doc's rollout says Phase 5 moves "each file store of section 1.2, one domain per PR, through the buffer, each with its import and verification (section 7)". Section 7 gives the order: "registry, then each agent's record in seq order, then the rest". The record is done, so the registry comes first.

Building starts once q615 lands. Each PR branches off the latest `main`. Branching off an unlanded branch is the fallback only if q615 is still queued when a PR is ready, as in Phase 4.

## What "moved" means in this phase

Each domain follows the record's path, and the decisions COO2 agreed for Phase 4 carry over:

- **Local writes stay as they are.** The app goes on writing the local store or file, synchronously. A background copy sends it to Postgres, sealed with the local store's key, in every mode that syncs.
- **Verify, then trust.** `aura db verify` reports each domain built so far, one line per domain, with a summary. It exits non-zero on anything but a match or a copy that is behind. `ShadowSync::primary_check` includes every built domain, so primary starts only when all of them verify clean.
- **The copy is the import.** Inserts are upserts on the natural key, and rows that already match are skipped, so an interrupted copy resumes and repeats nothing. That covers what `import_progress` was for in section 7; the doc is updated to say so, and the table isn't built.
- **No copy-down and no pruning.** Rows open only with this device's key until the per-org data key exists, so nothing is read back across devices, and local data is never deleted. Each domain is therefore a verified canonical copy, not yet the only one. Reading it from Postgres comes with the per-org key, as for the record.

## Shared machinery (in the first PR)

Two shapes cover every domain:

- **Keyed sets**: small, mutable rows, such as the registry, settings or placements. Each table has the org, the user, its key columns, a `digest` and a sealed `body`. The digest is BLAKE3 keyed with a key derived from the store key, so the clear column says nothing about the content. Each pass lists the local rows' digests, upserts the ones that differ and deletes the rows that are gone locally, in one `TenantTx`. Keyed sets sync every 30 s rather than every 5 s.
- **Append logs**: append-only rows under a parent, such as channel posts, workflow run events, trace steps and gate attempts. Each has a seq and a cursor per parent, like `agent_heads`, and syncs incrementally.

On the `aura-db` side, a `rows` module holds both shapes' queries. The table name comes from a closed `Table` enum, never from a string. On the harness side, `aura-store-shadow` gets a `Domain` trait: what to list locally, how to key it and which shape it is. The sync pass and verify loop over the registered domains.

Every table gets RLS enabled and forced, with the same policy as `record_entries`. Every query goes through a `TenantTx`. The append-heavy tables are `PARTITION BY HASH (org_id)` with 16 partitions (section 2.3). Each domain's migration is a new file, and merged migration files are never edited.

## The order: one PR each

| # | Domain | Shape | Source |
|---|---|---|---|
| 1 | Registry, plus the shared machinery: `agents`, `projects`, `registry_meta` | keyed | registry families |
| 2 | `runtime_capabilities`, `user_tool_defaults` | keyed | RocksDB |
| 3 | `agent_memories` | keyed | RocksDB |
| 4 | Channels: `channels`, `channel_members` (keyed), `channel_posts` (log) | both | RocksDB |
| 5 | Workflows: `workflows`, `workflow_runs` (keyed), `workflow_run_events` (log) | both | RocksDB |
| 6 | Hub processes: `process_history`, `approval_rules` | keyed | `aura-app` JSON files |
| 7 | `owed_reports` (the inbox's saved state) | keyed | `inbox-owed.json` |
| 8 | Integrations: `integrations`, `integration_secrets` | keyed | `integrations/` |
| 9 | Sessions and chat notes, with `blobs` (zstd, sealed, 8 MB chunks; values over 50 MB stay files) | keyed plus blobs | `sessions/` |
| 10 | `file_checkpoints` metadata (the copies stay files) | keyed | `checkpoints/` |
| 11 | Traces: `trace_runs` (keyed), `trace_steps` (log of `(agent, seq)` references, D6) | both | trace families, `AURA_HOME/runs/` |
| 12 | `gate_attempts` and replay criteria | log | `gate/` |
| 13 | Cloud: `cloud_placements`, `cloud_snapshots`, `cloud_saved_patches` | keyed | `AURA_HOME/cloud/` |
| 14 | Merge queue: `merge_queues`, `merge_queue_entries` (keyed), `merge_history` (log) | both | `merge-queue.json`, `merge-history.jsonl` |

The merge queue comes last because the queue runs from it. In this phase it is only copied and verified. Replacing its file locks with a row lock changes how the queue works, so it waits for its own step, and I will check with COO2 before that step.

The rule for adding domains in this order: earlier domains are dependencies of later ones, or are smaller and safer.

## What is not in Phase 5

- **The node's own families** (`memory_*`, `agent_skills`, `secrets` and the node's `processes`/`process_runs`): section 5 says machines never connect to Postgres. They go through the hub in Phase 6.
- **Key material, sign-in tokens, `.env`/`config.toml`, plans and tasks in `.aura/`, and build caches**: these stay files (section 1.4).
- **The inbox family**: pending transactions deleted on commit belong to the record's commit and move with the hub writes of Phase 6. They are not copied separately.

## Tests and checks for every PR

- A migration test: the tables exist with RLS forced, and another org's rows aren't visible through a `TenantTx`.
- Live tests in throwaway schemas through `.aura/queue-postgres.sh`, with no real data:
  - the copy round-trips;
  - a second pass sends nothing;
  - a local edit or delete follows;
  - verify catches a changed, missing or extra row;
  - `primary_check` refuses while the domain doesn't verify.
- Unit tests for the domain's local listing and its digest.
- `cargo fmt`, workspace clippy with `-D warnings`, the file-size check, and the tests of every crate changed, in `repos/aura-harness` and `repos/aura-db`.
- Changelog entries in each project the PR touches, and `docs/postgres-migration.md` updated in every PR. Each PR is reported to COO2 when it ships.

I stop only for a step that can't be undone, the merge queue's lock change, or anything that needs D11.
