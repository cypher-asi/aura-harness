### The cloud runner no longer hangs on its own lease renewal, and heal really restarts it

##### Fixed

- The merge queue's cloud runner could hang for good right after its
  landing push: a lease renewal that came due during the push waited
  for the lock the push held, and the processor awaited it in place of
  the push. Main and the lease moved on GitHub, but the runner never
  saved the entry as merged, never deleted its branch and kept
  reporting it under test (q824 on 2026-12-03). The run and the
  renewals are now polled side by side, so the renewal waits for the
  push to end.
- The app's heal "restart" of a stuck runner only reconnected to the
  same runner process. The runner's node now has `POST /v1/queue/restart`,
  which stops the runner (aborting it after 30 s) and starts a fresh one
  that keeps the lease and recovers the run it left running; the heal
  uses it, and starts the runner as before on a node without it. A
  runner's stop and release no longer wait forever on a stuck processor.
- The queue's git runs no askpass program (`GIT_ASKPASS` is empty), so
  a push without a login fails at once instead of waiting 5 minutes on
  a prompt nobody answers. Its push login tests run git apart from the
  machine's own setup (home, global and system config, config passed in
  the environment, `.netrc`, askpass), so a credential source there can
  neither answer the login nor hang it (q850, q851, q853).
