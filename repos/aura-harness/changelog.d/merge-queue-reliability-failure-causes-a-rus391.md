### Why merge queue entries fail, and what to fix first

##### Added

- `docs/merge-queue-reliability.md` covers every merge queue failure
  since 2026-11-29: the failure rate (about 1 run in 5), each failure's
  cause and what it cost, whether the queue's reports are enough to
  tell the causes apart, and a ranked list of fixes. It finds that the
  queue's diagnosis of broken main and flaky tests never runs on this
  repo, and that the pre-ship check is turned off.
