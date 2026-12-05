### A cloud member's plans show their tasks and how far it got

##### Fixed

- In the TASKS tab, a cloud member's work now sits under the plan it
  wrote and built, as a local member's work does. The hub never put a
  cloud member's turns on the task board: a cloud turn starts, streams
  and ends through code of its own, and its machine keeps no task board.
  Now a cloud turn's request is kept in the member's project folder.
  It becomes a task at its first tool call, its items follow the to-do
  lists the machine streams, and it ends with the turn, linked to the
  plan the turn wrote. The build of the factory's plan, and every
  request while that plan is building, belongs to that plan.
- A cloud member's plans no longer read 0/N once their work is done.
  Nothing on a cloud machine copies the member's to-do list into its
  plan files, and the hub followed only the plan it was building, until
  the app restarted. Now each plan read from a member's machine takes
  its step statuses from the `create_plan` and `todo_write` calls in the
  member's record, which the hub already copies. Existing plans are
  repaired too, as long as their calls are among the newest 4,000
  entries of that record.
