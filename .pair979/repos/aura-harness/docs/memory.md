# Agent memory

An agent's memories are records of the agent, kept by the kernel like
everything else it does. This page says how they are written, stored,
shown to the model and carried between machines.

## Memories are transactions

Every change to an agent's memories is one `System` transaction in the
agent's own record, with a `MemoryPayload` (`aura_core_types::memory`):

| Change | What it does |
|---|---|
| `Add { id, text, tags }` | a new memory |
| `Edit { id, text?, tags? }` | new text, new tags, or both |
| `Remove { id }` | drops the memory; its history stays in the record |
| `Import { source, memories }` | many at once, from a migration; applies once per source |

Each payload says who made it (`Agent`, `User`, `Extraction` or
`Migration`), when, and the prompt transaction of the turn it was made in.

`MemoryBook::apply` folds them, in sequence order, into the memories the
agent has. The fold is pure and total, so replaying the record always
rebuilds the same memories. A change it can't apply is kept in the log
and changes nothing: an add of an existing id, an edit or removal of a
missing one, or anything past the caps.

**Caps:**
- text is 1 to 2,000 characters;
- at most 8 tags of up to 40 characters;
- at most 500 memories per agent.

The kernel checks a change before writing it (`record_memory` in
`aura-agent-kernel`), so a refused change writes nothing.

## Storage

`aura-store-db` keeps an index of each agent's memories in the
`agent_memories` column family, sealed at rest in sealed mode:

| Key | Value |
|---|---|
| `agent_id (32) ++ memory_id (16)` | the `Memory`, JSON |
| `agent_id ++ [0xFF; 16]` | the import sources applied |

Every append path folds memory entries into the index in the same
`WriteBatch` as the record entries and the head, under the agent's
append lock: kernel appends, `write_system_entry`, batches and the cloud
replica copy. So the index never disagrees with the record, and a failed
commit writes neither. `RocksStore::rebuild_memories` refolds an agent's
record from the start, to repair a lost index.

`ReadStore` offers `memory_book`, `list_memories` and `memory_history`.
The history lists every transaction about one memory, oldest first.

## Tools and the prompt

Every agent, coordinators included, gets four tools that each record one
transaction (`aura-exec-tools/src/memory.rs`):

- `remember { text, tags? }`
- `edit_memory { id, text?, tags? }`
- `forget { id }`
- `recall { query?, id?, tag? }`: full texts, ranked by word overlap
  with the query and then by how recently they changed, up to 20

They're kept through a permanent agent's `tools:` list. The mode gate
classes `recall` as a read and the other three as bookkeeping, so plan
mode keeps them: they change memory, not files.

**The prompt.** Each turn's system prompt gets an `<agent_memories>` list
(`aura_engine::memory::memory_index`):
- the count, then the memories newest-changed first as `id · text`;
- each text cut to 160 characters;
- the whole list within 1,600 characters (about 400 tokens).

An agent without memories gets nothing. The context panel counts the
list as **Memory**.

## Cloud agents

A cloud agent's node records its memory transactions in the agent's
record on the machine, lists them in its turns and serves the tools. The
hub copies the record back with the rest (`append_replica_batch`), which
updates the hub's index in the same batch. So the hub and a later local
turn see them, and recalling the machine keeps them.

## The memory pipeline and legacy facts

`aura-context-memory` still extracts facts, events and procedures from
finished turns on the node. Once memories are records:

- **Legacy facts migrate once.** An agent's active agent-scope facts are
  brought into its record as one `Import` (source `legacy-facts`) on its
  first turn (`migrate_legacy_facts`). Each keeps its own creation time
  and its old id as `migrated_from`. Legacy rows stay where they were.
- **New facts become memories.** New agent-scope facts the pipeline finds
  become kernel memories through its `FactSink` (`RecordFactSink`),
  tagged `key:<key>`, as `key: value`. Finding the same key again edits
  that memory.
- **Agent facts aren't shown twice.** The pipeline's `<agent_memory>`
  block leaves agent-scope facts out, since the memory list already shows
  them.
- **Everything else is unchanged.** Events, procedures, and user- and
  project-scope facts work as before.
