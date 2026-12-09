### Coordinators stay on through a Stop

##### Fixed

- A Stop on a channel's coordinator no longer leaves it deaf: it ends the
  coordinator's current turn, commands and queue, then the coordinator takes
  its members' reports and the harness's notices again. Mail that comes
  while the stopped turn winds down waits and runs after it, instead of
  being dropped. A coordinator saved as stopped comes back on the next start.

##### Added

- `AURA_COORDINATOR_ALWAYS_ON` (on by default): set it to `0` to give
  coordinators the lasting Stop members keep.
