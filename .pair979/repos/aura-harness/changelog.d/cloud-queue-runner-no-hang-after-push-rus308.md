### The merge queue runner can't hang after its landing push

##### Fixed

- The cloud runner hung twice right after GitHub took its push to main
  (q824 on 2026-12-03, q844 on 2026-12-04 at 01:28 UTC). q844 was the
  q824 deadlock again: the runner ran a build from before that fix,
  since a runner found running kept its build until it was idle, and it
  landed all evening without a break.
- A busy runner on an older build now gets the hub's between entries:
  the app drains it (`POST /v1/queue/drain`: it finishes the entry under
  test and starts no other), and recycles it onto the hub's build once
  it says it is drained. Each ask holds it for 2 minutes, so a hub that
  goes away leaves a runner that goes on by itself; an older node that
  can't be drained keeps its build until it is idle, as before.
- The processor's watchdog also times each lease renewal: one still
  waiting after 10 minutes means the run holds the lease's lock for
  good, so the run is cut off in whatever step, 20 minutes before the
  step limit, and its entry runs again. One whose push had landed is
  recorded merged without a second push.
- A runner's start ends within 60 seconds, so the node's queue routes
  never hang behind it, and a whole start or recycle from the hub within
  60 minutes, so the app's poll and supervisor go on.
