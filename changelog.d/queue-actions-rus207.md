### The coordinator and the user can steer the merge queue

##### Added

- Coordinators can change their channel's merge queue: queue a failed
  entry again, cancel or move a waiting one to the front, let a parked
  one run, and hold or resume all landing (`queue_requeue`,
  `queue_cancel`, `queue_prioritize`, `queue_unpark`, `queue_hold`,
  `queue_resume`). An entry under test is never touched, and the
  entry's owner is told when someone else changed it.
- The QUEUE tab has the same actions as links: Queue again, Run next,
  Cancel, Let it run, Hold the queue and Resume the queue.
- With the cloud runner on, a change reaches the runner's queue too.
