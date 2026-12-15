### Checkpoints work on cloud machines with an older aura

##### Fixed

- Cloud members whose machine still runs an aura from before checkpoints
  ("unrecognized subcommand 'checkpoint'") are checkpointed and restored
  again: the hub puts its own build beside the installed one, once per
  build, and runs the checkpoint with it. The node keeps running, and
  its update still waits for a moment no turn runs.
