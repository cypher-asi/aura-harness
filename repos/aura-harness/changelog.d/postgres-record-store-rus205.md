### The kernel record on Postgres

##### Added

- The Postgres schema now holds each agent's record: its append-only
  entries (16 partitions by organization) and its head, behind row-level
  security. `aura db migrate` adds them. Nothing writes there yet; the
  app keeps its local store until the sync to Postgres lands.
- `aura-db` appends to it with the same guarantees as the local store.
  A batch lands whole or not at all. Entries run on from the head with no
  gap or duplicate, and their hash chain is checked. One writer at a time
  holds an agent, through a lease. A retried batch is harmless, and two
  writers who diverged are caught as a split brain. A replay returns the
  exact bytes stored, in order.
