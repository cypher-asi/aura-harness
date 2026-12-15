### A merge queue stopped mid-landing records the landing

##### Fixed

- A planned stop of the merge queue (a restart or release) that came
  while a run was landing could put the landed entry back as queued,
  unrecorded and uncharged. The integrator marks its run ended before the
  processor has saved its record and the entry's end, and the stop,
  seeing no git work under way, dropped the step in that window. A run
  whose integrator returned now counts as still at work until its end is
  saved, within the same 20 s grace, so a landing that reached the
  target is recorded as merged.
- Three tests of `aura-exec-merge-queue` that failed now and then in
  busy test runs are deterministic: the stop tests wait on the stop
  instead of a 300 ms sleep, the stale-lock test waits for git's first
  output before scanning for it (the kernel names a new process only
  after `spawn` returns), and the fake `gh` and hook scripts are written
  with `write_executable`, so no forked child can make them "Text file
  busy".
