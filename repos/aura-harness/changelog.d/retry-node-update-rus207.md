### A cloud machine whose update didn't take is updated again

##### Fixed

- When the hub installed its build on a machine but the node still
  reported the old build afterwards (its restart didn't take, or the
  claim after it failed), the hub never tried again, and the agent's
  commit and ship tools stayed off for good. Now only a node too old to
  report its build is given a build once; any other is tried again, and
  an install counts only once the node has reported back.
- `git_start_task` no longer refuses to start a task because of plan
  files in the workspace; commits leave those out anyway.
