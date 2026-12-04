### Completed todos show as done in the tasks panel and the open plan

##### Fixed

- A plan opened as a document now checks its todos off as the agent completes them. Before, it kept the todos it read when it opened, unchecked. A cloud member's plan opens with the progress the hub follows, not its machine's file, which nothing updates as the member works.
- The channel's TASKS tab now follows a cloud member's plan step by step as it builds and ships. Before, it stayed at 0/N, because only the member's own plan row was told.
- A member's report now closes its todo as soon as the coordinator's turn starts. Before, the todo stayed open until the turn's first model reply, and for good if that call failed or was stopped.
