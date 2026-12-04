### The merge queue roadmap names the watchdog's stop correctly

##### Fixed

- `docs/merge-queue-roadmap.md` §3.1 said the machine's watchdog stops
  the runner with `QueueRunner::stop`; it calls
  `QueueRunner::stop_for_trouble`, which charges the running entry an
  attempt, as the same section says further down.
