### Cloud machines no longer fill their disks

##### Fixed

- Long-running cloud machines filled their 98 GiB disks until the node
  could no longer write its own database ("No space left on device") and
  every turn failed. The cause was the build cache: agents build and
  test all day, and cargo's incremental cache under `target/` grows with
  every build while nothing on the machine ever deletes it. On this
  repo it was 48 GiB of a 68 GiB `target/`.
  - **Before each turn:** a cloud machine now checks its disk. From 85%
    full it deletes the workspace's incremental caches, which are safe
    to drop because cargo rebuilds what changed.
  - **At 95%:** if the disk is still that full after that, the turn is
    refused with a clear "disk full" message saying what to delete,
    instead of failing halfway.
  - **A warning first:** the agent's chat says, once, when its machine
    passes 85%.
