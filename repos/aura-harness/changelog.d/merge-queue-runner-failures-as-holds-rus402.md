### The merge queue holds for its runner's trouble instead of failing the entry

##### Changed

- When the runner's machine, its tools or GitHub can't do the work, the merge queue now holds with a reason and the entry keeps its place, uncharged, instead of failing it and telling its agent to fix a branch that was fine. Network and GitHub errors from git hold as `forge_unavailable`; the machine's own (git that won't start, a full disk, a stale lock, a local timeout) as the new `runner` hold kind, retried after 10 minutes or as soon as main moves.
- A check that fails the way a runner does (it couldn't start, exit 127, a stale linker cache, an old rustc, a missing manifest, a full disk) runs once more on a clean incremental build cache. Failing again the same way, it runs on plain main: failing there too holds the queue; passing there fails the entry, saying it fails on the merge and passes on main.
- A fetch that can't find the entry's branch asks the remote again: a branch it still lists holds, one it lacks fails the entry as gone. A target branch the remote lacks holds.
- Held runs are recorded in `merge-runs.jsonl` with outcome `held` and cause `runner` or `forge`. `queue_status` shows the queue's own hold as `hold` (kind, reason, since, retry time, the runner's output), and the agent of a held entry is told it waits through no fault of its own.
