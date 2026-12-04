### The merge queue tells a broken main and a flaky test apart again

##### Fixed

- When a test failed under a script check such as
  `.aura/queue-check.sh`, the merge queue charged the failure to the
  entry straight away. It never ran the test again, so a main that was
  already broken failed every entry after it, and a flaky test failed
  whichever entry hit it. Now the check runs again on the merge (a pass
  marks the test flaky and the entry lands). Then the failing tests run
  on plain main over the same crates. If main fails them too, the queue
  holds as a broken main, names the suspects, and charges no entry.
  `queue-check.sh` reads `AURA_QUEUE_TIP` and `AURA_QUEUE_TESTS` for
  this.
