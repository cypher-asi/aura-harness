### The merge queue runner's last result survives its upgrade, and its build is checked only against a known one

##### Fixed

- The app reads and mirrors the cloud runner's queue once more just
  before it recycles the runner onto a newer aura build, so the result
  of the run it just finished reaches the hub and the agent that queued
  it, rather than the hub showing that entry testing for an hour. While
  that read fails or a run is still under way there, the upgrade waits
  for a later poll.
- A runner is no longer called up to date while the hub is still
  rebuilding or adopting its own cloud build: the check answers
  unknown, logs `outdated=unknown`, and the app asks again within a
  minute, so an idle runner doesn't keep the old build until its next
  poll.
