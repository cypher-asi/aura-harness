### The workflow canvas, checked end to end

##### Added

- A test runs the terminal UI's workflow canvas against the real
  workflow session: opening shows the stored graph, a dragged node is
  saved where it was dropped, a save refused because another save came
  first reloads the stored graph and keeps both changes, and a run's
  history and each node's status follow the engine to the end.
