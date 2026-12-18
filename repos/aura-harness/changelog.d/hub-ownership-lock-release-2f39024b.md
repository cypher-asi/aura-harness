### Ownership and workspace locks are released when their holder ends

##### Fixed

- Opening a paired hub right after a transition no longer refuses with
  "cannot exclusively lock hub ownership" when the process happened to
  be starting a child at that moment. The lock is now unlocked explicitly
  instead of on close, which a forked child's inherited handle could
  delay. This also stops the
  `session_cannot_start_on_either_side_of_an_unacknowledged_handoff`
  test from failing intermittently in full test runs.
- On a cloud node, the seed staging lock and the work-recovery
  repository lock are released the same way, so a seed transfer or
  recovery that follows another no longer gets a spurious "locked" or
  "repository busy".
