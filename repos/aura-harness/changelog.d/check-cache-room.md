### A merge queue check makes room in its build cache before it builds

##### Fixed

- `.aura/queue-check.sh` checks the disk under the build cache the queue
  gives it (`CARGO_TARGET_DIR`) before anything compiles. At 85% full
  (`AURA_QUEUE_CACHE_FULL`) it deletes the cache's `incremental`
  folders, then the whole cache if the disk is still that full, and says
  so in the entry's result. The queue's cache and the pre-ship check's
  can no longer fill a runner's disk between the hub's own cleanups. A
  check without `CARGO_TARGET_DIR` deletes nothing.
