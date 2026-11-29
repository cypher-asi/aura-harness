### Agents say which workflow started them

##### Added

- An agent started for a step of a workflow's run now records which
  workflow, run and step started it, on its row in the agent registry,
  set once when it is made, and its row in the agents list carries the
  same, titled after the workflow and step. Agents registered before
  this load as before. Its prompt is now just the step's instructions,
  without the marker block it used to open with.
