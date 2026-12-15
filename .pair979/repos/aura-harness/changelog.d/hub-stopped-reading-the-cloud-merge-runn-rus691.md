### The hub follows a cloud merge runner that keeps landing

##### Fixed

- The hub could stop reading the cloud merge runner while the runner kept landing. It then showed a landed entry as testing for good and numbered new pushes itself, with numbers that clashed with the runner's (2026-12-07, q1389 to q1398). Fixes:
  - A runner on a build from before the repository-ID check is now linked and upgraded onto the hub's build between entries. Before, it was refused and held, which never stopped it landing.
  - A recycle whose machine never went to sleep keeps the old link.
  - Mirrored runs the target holds are settled even while no runner is linked.
  - A hand-back the runner never heard of (it renewed its lease since) returns the queue to the runner at once.
  - A runner that renews its lease is no longer recycled because the hub can't reach it.
