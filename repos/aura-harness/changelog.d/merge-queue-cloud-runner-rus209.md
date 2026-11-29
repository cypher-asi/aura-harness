### The merge queue's cloud runner

##### Added

- A merge queue runner that one repo's queue can run on a cloud machine
  of its own: it lands only while it holds the landing lease, keeps a
  build cache (`CARGO_TARGET_DIR`) that survives every entry and restart,
  and recovers an entry a crash cut off. A cloud node serves it at
  `/v1/queue/*` (start, entries, files, page, handoff, release), and the
  hub calls it through its node client.
- The hub's side of it: every push goes into the hub's own queue first
  and then to the runner, each poll mirrors the runner's queue into the
  hub's (so the Queue tab and agent notices work as before), the hub
  takes over only after the runner missed three polls and its lease
  expired, and hands the queue back when the runner returns.
- The runner's machine: one per repository, labelled so the agents'
  orphan sweep leaves it alone, with an idle policy (hibernate after 30
  minutes by default) and a cost estimate. Off unless
  `AURA_QUEUE_RUNNER` is set; nothing starts a real machine yet. See
  `docs/merge-queue-runner.md`.
