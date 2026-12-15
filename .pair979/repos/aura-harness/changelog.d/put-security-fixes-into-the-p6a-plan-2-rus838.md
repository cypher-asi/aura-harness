### Design: the cloud hub runs no agent and holds keys safely

##### Changed

- `docs/aura-in-the-cloud.md`, from P6a onwards, now follows REV97's
  security review. P6a adds cloud-hub mode (`aura hub serve --cloud`). In
  that mode the hub runs no agent, no typed command and no local landing.
  It places every agent on a machine, coordinators included, which moves
  coordinator placement from P7 into P6a, ahead of P6b's key handoff. The
  hub runs as its own `aura-hub` user without sudo. Cloud hub builds
  never have `local-shell`. Preview links are dropped from the hub. The
  device checks all of this before it registers the hub or hands over
  keys, and each phase's tests cover these rules.
