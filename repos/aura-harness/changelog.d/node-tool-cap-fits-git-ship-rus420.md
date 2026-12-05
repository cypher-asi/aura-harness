### Cloud agents' tool calls get 10 minutes, like the hub's

##### Fixed

- A cloud agent's tool call may now run 10 minutes, as on the hub,
  instead of the agent loop's 5-minute default. On a cloud machine,
  `git_ship`'s pre-ship check (often 4 minutes or more) was dropped with
  the rest of the ship at 5 minutes, so nothing was pushed. Its
  9-minute budget is now below the limit on both, and a test keeps it
  there.
