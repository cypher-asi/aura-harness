### A new machine boxd still has pending is waited for, and retried fast

##### Fixed

- boxd answers a new machine's creation while the machine is still
  pending. A command sent then, the first step of a snapshot builder,
  failed after a few seconds with `wake timed out: VM … still pending`.
  New machines, builders and agents alike, are now waited for until
  they run, up to 5 minutes, with the wait shown on the start's console.
  A builder step boxd turns away that way waits for it and runs again.
- That failure, and boxd errors such as `FailedPrecondition`,
  `Unavailable` and `DeadlineExceeded`, now count as the machine's
  failures, not the project's. A start that fails on one takes the
  quick retries instead of being held for 10 minutes as a project that
  doesn't build.
