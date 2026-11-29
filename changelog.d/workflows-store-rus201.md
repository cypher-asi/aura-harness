### Workflows are stored

##### Added

- Workflows and their runs are kept in the agent database, sealed like
  the rest of it, in three new column families. Each save keeps the
  version before it, a save made on an older version is refused so two
  editors can't overwrite each other, and each workflow keeps its last
  200 runs, rebuilt from their events.
- The session answers the workflow API for real: create, duplicate,
  open, save, rename, enable, delete, history and run logs. New
  workflows start disabled, one that can't run can't be enabled, and
  every change sends the list again. Running them comes with the engine.
