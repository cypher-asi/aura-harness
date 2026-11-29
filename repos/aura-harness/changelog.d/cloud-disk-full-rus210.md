### A cloud agent whose disk filled up recovers on its next turn

##### Fixed

- A cloud turn that fails because its machine's disk is full, whether
  the node can't write its database ("No space left on device") or it
  refuses the turn at 95%, no longer leaves the agent stuck. The hub
  clears the workspace's build caches under `target/` over boxd's own
  exec API, which works without the node, restarts the node and runs
  the turn once more. The chat says what was freed ("Freed 41.0 GiB of
  build files"). Only `target/` is cleaned: never sources, git or the
  node's data. Nothing freed means no retry, and the chat says why.
- Builds on cloud machines no longer keep incremental caches
  (`CARGO_INCREMENTAL=0`), on machines made before this too, so
  `target/` stops growing by tens of GiB.

##### Added

- An agent's row warns while its cloud machine's disk is 85% full or
  more: "Low disk: 6.2 GiB free of 98.0 GiB", and its cloud mark turns
  the warning color.
