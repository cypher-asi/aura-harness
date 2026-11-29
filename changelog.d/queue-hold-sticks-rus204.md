### A merge queue hold lasts until someone resumes it

##### Fixed

- `queue_status` showed `held: null` right after `queue_hold`: it read only
  the queue's own holds, never one made by hand. It now reports a hold made
  by hand as `held` ("held by COO2: why") and in a new `paused` field
  (`by`, `reason`, `since`).
- With the cloud runner, a hold lived in two queue files that nothing kept
  in step. A hold made while the hub held the lease never reached the
  runner, and a runner on a new machine started with none, so the runner
  landed through it. The hub's queue file now keeps the hold: every poll,
  and every hand-back before the lease goes, makes the runner's match it.
  A hold or resume while the runner is out of reach is made on the hub and
  reaches the runner when it answers, instead of being refused.
- The runner's `/v1/queue/act` used the hub's entry id on the runner's queue,
  where ids differ; it now finds the entry by branch and head.
