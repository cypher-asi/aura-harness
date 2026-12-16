### Continue working locally during cloud outages

##### Added

- `/local force` moves a machine's agents to saved local copies without contacting
  boxd. `/local all` does this for owned cloud agents and hands merge queues back
  to this computer. Repeat the request to confirm after reviewing the recovery
  limits. Both are available during restart recovery and from HOST.

##### Fixed

- Channel members get isolated local checkouts and their local placement is saved.
  Unreachable VMs are retained for recovery, excluded from automatic adoption and
  orphan deletion, and late remote copies cannot overwrite local sessions.
- Cloud runner stops open local eligibility immediately, cancel pending startup
  and polls, and survive restart. Landing still requires the existing remote
  lease to be released or expire.
