### git_ship ends inside its tool call, and cloud runners follow hub rebuilds

##### Fixed

- `git_ship` no longer hangs until the agent's 10-minute tool limit with
  nothing pushed. The whole ship now runs within 9 minutes
  (`git_tool::SHIP_BUDGET`). The pre-ship check gets what is left after
  the time the push needs, and a check cut off there ships anyway with
  "did not finish within Ns" in its answer, as a check that times out
  always has; the merge queue still tests the entry. A ship with no time
  left skips the check and says so.
- A merge queue runner linked before the hub finished rebuilding its
  cloud build now gets the new build too. The hub compares the runner's
  build with its own on every poll, not only when it links to the runner,
  so an idle runner is upgraded at once and a busy one between entries.
  Before, runners stayed on the build they were linked with until they
  went idle and were restarted.

##### Changed

- The merge queue's "Another merge queue lands for this repo; waiting"
  log line names the repo and the holder, and is logged once per holder
  instead of at every renewal of its lease. Two repos' waiting queues,
  logged unlabelled once a minute each, read as one lease switching
  between two runners.
