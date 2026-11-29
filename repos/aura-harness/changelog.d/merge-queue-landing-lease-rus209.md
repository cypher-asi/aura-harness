### The merge queue's landing lease

##### Added

- A landing lease for repos where more than one merge queue may run
  (the planned cloud runner and the hub): a ref on the remote,
  `refs/aura-queue/lease`, naming its owner, epoch and expiry, changed
  only by compare-and-swap. A queue lands only while it holds the lease,
  and every push that moves the target renews it in the same atomic
  push, so a queue that lost the lease moves nothing, whatever its clock
  says. An expired lease is taken over after a two-minute margin. A queue
  taking over records entries already on the target as merged without
  pushing them again. Off unless a queue is given a lease
  (`GitIntegrator::with_lease`); see `docs/merge-queue-runner.md` §5.
