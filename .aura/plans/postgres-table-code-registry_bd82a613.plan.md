---
name: Postgres Table code registry
overview: Make aura_db::Table in rows.rs the one place every Phase 5 store's keyed_rows code is assigned, with a frozen-list test, ship it alone, and tell the store owners.
created_at: 2026-11-30T04:01:51Z
author: f62a6c118e42caf62cf77f4c5d6300b388d5cbada689aa3d0b32c8cabededc07
model: claude/claude-opus-5-5
machine: aura-rus205-f62a
todos:
- id: rows
  content: Add every Phase 5 Table variant with its code and name in rows.rs, plus the pinned-list test
  status: pending
- id: doc
  content: Update the doc's code list, add the dev-database note, write the changelog entries
  status: pending
- id: test
  content: cargo test and clippy for aura-db; check that aura-harness still builds against it
  status: pending
- id: ship
  content: git_ship the registry PR
  status: pending
- id: tell
  content: 'Message the agents: the list, the owners, the domains() signature, the answers to RUS197, FEN6, RUS198 and RUS199'
  status: pending
---

# Postgres Table code registry

Make aura_db::Table in rows.rs the one place every Phase 5 store's keyed_rows code is assigned, with a frozen-list test, ship it alone, and tell the store owners.

## Todos

- [ ] Add every Phase 5 Table variant with its code and name in rows.rs, plus the pinned-list test
- [ ] Update the doc's code list, add the dev-database note, write the changelog entries
- [ ] cargo test and clippy for aura-db; check that aura-harness still builds against it
- [ ] git_ship the registry PR
- [ ] Message the agents: the list, the owners, the domains() signature, the answers to RUS197, FEN6, RUS198 and RUS199

<!-- end of generated header: edit below -->

## The list

`repos/aura-db/crates/aura-db/src/rows.rs` gets every Phase 5 table as a `Table` variant now, so store PRs only use them:

| Codes | Store | Tables |
|---|---|---|
| 1-5 | registry, settings (main) | agents, projects, registry_meta, runtime_capabilities, user_tool_defaults |
| 6 | memories | memories |
| 7-9 | channels (RUS197) | channels, channel_members, channel_posts |
| 10-12 | workflows (RUS201) | workflows, workflow_runs, workflow_run_events |
| 13-14 | process history, approvals (RUS203, main) | process_history, approval_rules |
| 15 | owed reports (RUS199) | owed_reports |
| 16-17 | integrations (RUS204) | integrations, integration_secrets |
| 18-19 | Gate (main) | gate_attempts, gate_replay_criteria |
| 20-21 | sessions | sessions, chat_notes |
| 22 | file checkpoints (FEN6) | file_checkpoints |
| 23-24 | traces | trace_runs, trace_steps |
| 25-27 | cloud state (RUS198) | cloud_placements, cloud_snapshots, cloud_saved_patches |
| 40-41 | merge queue (main) | merge_queues, merge_history |

The merge queue keeps 40 and 41: it is already on main, and they are above 20 as asked, so nothing that landed moves.

## Tests

The existing test checks that codes and names are unique and that `ALL` is in code order. A new test pins the whole list, each code with its name, so a PR that reuses or moves a code fails in `aura-db`.

## Doc and changelog

`docs/postgres-migration.md` section 2.2 "As built" lists every code. It also says that rows copied under an earlier code exist only in dev databases (the default mode is `off`), and that resetting that writer's `keyed_rows` lets the next pass copy everything again. Changelog entries go in `repos/aura-db/changelog.d/` and `repos/aura-harness/changelog.d/`.

## After shipping

Message the 11 agents with the list, the owners of the overlapping stores, and the shared registration point: one line each in `aura-app` `db_shadow::domains(store, data_dir, secondary)` in `db_shadow/mod.rs`, with no new parameters.
