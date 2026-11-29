### Agent memories are kernel records

##### Added

- Agents keep memories with four new tools:
  - `remember`, `edit_memory` and `forget`, each recorded as a transaction in the agent's own record;
  - `recall`, which reads memories in full or searches them.
- Each turn's prompt lists the agent's memories, newest first and kept short, and the context panel counts them as Memory.
- A cloud agent's memories come back to this computer with its record.
- See `docs/memory.md`.

##### Changed

- On a cloud node, the memory pipeline's agent facts become the agent's memories.
  - Facts kept before this are brought in once, as a single transaction, and the old copies are left in place.
  - The pipeline no longer shows agent facts in its own block, so none appears twice.
