### The merge queue keeps a record of every run

##### Added

- Every merge queue run is now one line of `merge-runs.jsonl` in the queue's folder: a single entry, a batch, a pipeline or a tree round, each bisection round numbered, and each run cut off by a stop, a restart, a crash or a stall. A line has the run's entries, its base, tested merge and landed commits, its start, end and time per step, how it ended (landed, partly, failed, split, requeued, held, interrupted) and whose fault that was (clean, flaky, entry, conflict, batch, target_broken, forge, lease, timeout, stall, restart, runner, cancelled, other). The file survives restarts and is cut to its newest 4 MiB past 8 MiB.
- The cloud runner sends its newest runs on the page the hub already polls, and the hub keeps a copy. An older hub or runner still works: it ignores the runs or sends none.
- `queue_status` shows the newest runs as `recent_runs` (a new `runs` argument asks for up to 50) and `run_stats`, with counts by outcome and cause and minutes per cause, so the queue's failure rate and its causes can be read from its own data. `docs/merge-queue-reliability.md` section 9 says how to read them.
