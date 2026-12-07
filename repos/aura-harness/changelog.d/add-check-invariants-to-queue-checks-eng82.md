### The merge queue enforces the architectural invariants

##### Changed

- The merge queue's check (`.aura/queue-check.sh`) now runs the invariant
  bands (`scripts/check_invariants.sh`, docs/invariants.md) right after
  the 500-line file limit, before any lint, build or test, for the build,
  the test and the pre-ship check. An entry that brings a violation, such
  as a `Command::new("git")` outside the declared call sites, fails, and
  the output ends with each violation's file, line and band. Violations
  the target already has in files the entry doesn't touch are a note; an
  entry that edits the script's allowlists answers for every violation.
  Before, only the GitHub `invariants.yml` workflow ran the check, which
  the queue doesn't wait for, so violations could land.
  `AURA_QUEUE_INVARIANTS=0` turns it off.
