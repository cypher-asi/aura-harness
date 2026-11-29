### Load runs that can be compared, the cause of every slow frame, and code highlighted below the UI

##### Added

- `scripts/load-runs.sh` measures builds against each other. It takes
  commits, or `.` for the checkout as it is, builds each one's load
  harness once into one target directory, and runs them in interleaved
  rounds, each in a fresh process. It prints each build's median and
  range, and calls a build better or worse only when the difference
  outgrows the spread and four in five rounds agree. Over eleven runs
  of the same code, key-to-frame p99 had ranged from 5 to 20 ms, so a
  change judged on one to three runs could be misread.
- With `AURA_LOAD_SUMMARY=<file>` the load harness adds one
  tab-separated line per run. Its report counts, per 1,000, the frames
  over 8 and 16 ms and the keys over 16 ms, which move less from run to
  run than the longest sample. `AURA_LOAD_UI_CPUS=0-3` keeps the UI
  thread on those CPUs.
- The load harness says why each slow frame was slow. The terminal UI
  notes what happened between two frames (a switch, history arriving,
  replies finishing, highlighting handed out or dropped) and what the
  chat's layout did, and the report lists the slowest frames with what
  came before each, the frames over 8 ms by cause, and how long the UI
  thread waited for a CPU. `AURA_LOAD_TRACE` writes every frame to a
  CSV file. The notes only count, and stay off unless a test asks for
  them.
- A load run can space frames further apart with
  `AURA_LOAD_MIN_FRAME_MS`, and `AURA_LOAD_COMMANDS` sets how many kinds
  of the UI's commands its report lists.

##### Changed

- In the terminal and the desktop app, the threads that highlight long
  code while it is drawn plain run below the UI in CPU priority,
  `AURA_RUNTIME_NICE` levels as the runtime's threads do, since no frame
  waits for them. They also skip a code block that is gone before they
  reach it.

##### Fixed

- Editing `scripts/load-runs.sh` during a batch of runs no longer breaks
  the batch.
