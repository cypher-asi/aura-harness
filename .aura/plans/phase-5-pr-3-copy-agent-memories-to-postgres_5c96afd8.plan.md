---
name: 'Phase 5, PR 3: copy agent memories to Postgres'
overview: Copy each agent's memories (the agent_memories family) to Postgres as keyed rows under Table::AgentMemories (code 6), verified like the other stores, built on main in the memories slot.
created_at: 2026-11-30T04:34:33Z
author: f62a6c118e42caf62cf77f4c5d6300b388d5cbada689aa3d0b32c8cabededc07
model: claude/claude-opus-5-5
machine: aura-rus205-f62a
todos:
- id: domain
  content: Add domains/memories.rs (MEMORIES, Families::memories) and a pub(super) Families constructor
  status: pending
- id: register
  content: 'Register memories in its slots: domains/mod.rs, db_shadow::domains'
  status: pending
- id: tests
  content: Unit test and live test (sync, verify Match, sealed bodies)
  status: pending
- id: docs
  content: Docs 7.1 entry and changelog entries
  status: pending
- id: check
  content: fmt, clippy, tests incl. live Postgres
  status: pending
- id: ship
  content: Wait for RUS209's integration PR, merge main, git_ship
  status: pending
---

# Phase 5, PR 3: copy agent memories to Postgres

Copy each agent's memories (the agent_memories family) to Postgres as keyed rows under Table::AgentMemories (code 6), verified like the other stores, built on main in the memories slot.

## Todos

- [ ] Add domains/memories.rs (MEMORIES, Families::memories) and a pub(super) Families constructor
- [ ] Register memories in its slots: domains/mod.rs, db_shadow::domains
- [ ] Unit test and live test (sync, verify Match, sealed bodies)
- [ ] Docs 7.1 entry and changelog entries
- [ ] fmt, clippy, tests incl. live Postgres
- [ ] Wait for RUS209's integration PR, merge main, git_ship

<!-- end of generated header: edit below -->

## Context

#312 (the per-store slots) is already merged on main (q650, `00f609d8`), so it can't be closed or dropped. COO2 is told so in the report and can decide on a revert. Memories is built on main as it is, which contains `f041099f`.

## The store

Memories are one RocksDB column family, `cf::AGENT_MEMORIES` (#201), folded from each agent's record. It is copied the way the agent settings are: a `Families` domain, each row the family's key and opened value as stored, into `Table::AgentMemories` (6, `memories`). The node's `memory_*` families wait for phase 6.

- A new module `domains/memories.rs` holds `MEMORIES` and `Families::memories(store)`, under the `6: memories` slot.
- `families.rs` gets one `pub(super)` constructor so a sibling module can build a `Families` without its fields becoming public.
- `aura-app`'s `db_shadow::domains` gets one line in the memories slot. `family_values` reads without a snapshot, so no secondary flag is needed.

## Tests

- A unit test checks that the domain's tables are its families' tables.
- A live test writes a memory through the record, syncs, verifies `Match`, and checks that no body in `keyed_rows` contains the memory's text, which shows bodies are sealed.

## Docs and ship

The memories entry in section 7.1 changes from "Not copied yet", and changelog entries are added. The PR ships with `git_ship` only after RUS209's integration PR lands, merging main first.
