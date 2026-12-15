### Cloud hub activation steps, checked against a fake boxd

##### Added

- The building blocks a desktop uses to activate a cloud hub: create the
  hub's machine private, isolated and labelled as the hub (one per
  install); install its unit; check that it runs `--cloud` as
  `aura-hub` with no sudo from a build without `local-shell`, and that
  boxd sees the machine as isolated and private; check that the hub's
  own boxd key can't reach that machine; and hand the key over on stdin
  into a `0600` file only the hub's user can read. Each step stops, saying
  why, on any other answer.

##### Changed

- Cloud machines know whether they are shared with their boxd org. A
  cloud hub makes its agents' machines shared, so its own `org`-kind key
  reaches them and not the hub's private machine; a hub on your own
  computer makes them private, as before. The orphan sweep never removes
  a hub's machine.
