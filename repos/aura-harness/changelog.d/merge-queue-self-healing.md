### The merge queue gets itself going again

##### Changed

- The app now watches the cloud merge queue runner using things the
  runner can't misreport: its landing lease on GitHub, whether its node
  answers, and when a run last started or ended in the app's own copy of
  the queue. A runner whose lease ran out, whose node stopped answering,
  or that starts nothing while merges wait gets its machine restarted
  (put to sleep and woken on the app's build) up to twice. If it still
  lands nothing, merges land on this computer and the runner is tried
  again an hour later. This replaces the old restart-in-place, which
  needed the stuck runner to answer and forgot its progress when the
  app restarted.
- Recovery progress is saved with the queue, so quitting or restarting
  the app no longer starts it over.
- A runner on an older build than the app's is moved onto the app's
  build when it is idle, at most every 6 hours, or right away when it is
  in trouble.
- While the app restarts a runner, the QUEUE line and the runner's
  member row say what it found and what it does next. Waiting rows in
  IN FLIGHT say what they wait for when there is no start estimate.

##### Fixed

- A merge run that hangs outside its builds and tests (a git call, the
  landing push, a GitHub call) is cut off after 30 minutes. Its entry
  goes back in line and the queue goes on, instead of waiting forever.
