### Cloud machines no longer fill their disks with build files

##### Fixed

- A cloud agent whose builds filled its machine's disk no longer dies
  there. Before, every turn failed with "No space left on device" once
  `/workspace/target` filled up (the node couldn't even record the
  prompt), and nothing ever cleaned it. Now builds on cloud machines run
  without incremental files (`CARGO_INCREMENTAL=0`), the node deletes
  stale build files under `target/` before a turn when less than 10 GB
  or 15% of the disk is free, and a turn that still fails on a full disk
  has its build files cleaned by the hub and is retried once. Only
  `target/` is cleaned: never sources, git or the node's data.
- An agent's row warns when its machine is low on disk ("Low disk: 6.2
  GB free of 98 GB"), its chat says so once, and says what a cleanup
  freed ("Freed 41 GB of build files").
