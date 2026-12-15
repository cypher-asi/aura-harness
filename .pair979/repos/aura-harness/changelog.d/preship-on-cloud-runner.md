### Pre-ship checks run on the merge runner

##### Changed

- `git_ship`'s pre-ship check now runs on the repo's cloud merge runner,
  in a worktree and warm build cache of its own, instead of on the
  agent's computer. The agent's computer runs it only when no runner
  answers, and the ship says why. Only a check that ran and failed stops
  the ship, as before.
- The runner serves `POST /v1/queue/preship` and
  `GET /v1/queue/preship/{id}`, and deletes `refs/aura-preship/*` refs a
  ship left behind once unchanged for 24 hours. See
  `docs/merge-queue-runner.md` §7, "Pre-ship check".
