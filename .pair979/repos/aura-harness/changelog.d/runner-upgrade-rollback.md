### A merge queue runner's new build is on probation

##### Added

- A cloud runner on a new aura build is on probation until it lands an
  entry. When three of its runs in a row stall, run past their limit,
  hold for runner trouble or fail the same way on different branches,
  landing nothing, and the build before didn't have that trouble, the
  app rejects the build: it logs a warning naming it, the runner's
  QUEUE tab line says so, and the runner isn't offered that build again
  until the hub's build changes. The runner is put back on the build it
  ran before, which every install now keeps on the machine, and its node
  restarted on it; a recycled runner isn't given the rejected build
  again either. See `docs/merge-queue-runner.md`, "Upgrade probation".
