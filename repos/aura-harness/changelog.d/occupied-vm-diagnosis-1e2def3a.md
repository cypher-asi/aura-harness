### Managed placement stops at an occupied slot

##### Changed

- When placement finds an untracked managed VM or Aura reports an occupied slot, the client requests one read-only comparison through the signed-in VM API. A match points to the original hub assignment. Conflicting, missing or unreadable evidence points to support. The check never retries placement, adopts, wakes or removes a VM.
