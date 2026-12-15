### Channel agents start in the cloud after main moves on

##### Fixed

- A channel member's cloud machine starts again once `origin`'s merge
  target has commits its project snapshot lacks. Before, every such
  start failed at "Syncing project files" with `fatal: couldn't find
  remote ref HEAD`, and its retries failed the same way.
