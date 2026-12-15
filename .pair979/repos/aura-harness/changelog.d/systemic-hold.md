### The merge queue holds on a cause several branches share

##### Added

- When entries of three branches in a row end the same way, in the same
  step and for the same cause, with nothing landing between them, the
  merge queue stops failing them. It holds once, naming the cause
  (`hold.kind = "systemic"` in `queue_status`), and puts those entries
  back to wait uncharged until the target moves or 30 minutes pass.
  Members are told not to change their branches for it, and the
  coordinator is asked to give the cause one owner. Different causes
  never count together, and a landing starts the count again. See
  `docs/merge-queue-runner.md`, "A cause several branches share".
