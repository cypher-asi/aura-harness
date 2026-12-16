### The merge queue's pre-ship check is on for this repo

##### Changed

- `.aura/merge-queue.toml` now sets `preship = "bash .aura/queue-check.sh
  test"`. `git_ship` runs the queue's own test on the branch merged with
  main before it pushes. A test that fails stops the push, so the agent
  fixes it on its own branch instead of failing a queue batch. A check
  that can't finish lets the ship go on on builds since
  `aura/preship-check-on-rus391`. `AURA_PRESHIP=0` skips it.
