### The workflow canvas talks to the workflows core

##### Added

- Opening a workflow from WORKFLOWS asks the core for it and its runs,
  and its canvas shows the stored graph. Each edit on the canvas is
  saved as the whole graph against the version it was made on; what the
  canvas doesn't edit (a node's label, its retries, the schedule's
  catch-up) is kept as it was.
- A save refused because the workflow changed elsewhere reloads the
  stored version, replays onto it the edits that still fit, saves
  again, and says on the canvas how many could not be kept.
- Runs and their steps show as the core reports them: the history, a
  run's log asked for when it is opened, and each node's status on the
  canvas while it runs. A refused request shows on the canvas.
