### A push from a separate clone no longer stalls the merge queue

##### Fixed

- An agent working in its own clone of a channel project's repo (a
  folder with its own `.git`, the same GitHub `origin`) now ships into
  the project's merge queue. Before, its push opened a second queue for
  the same GitHub repo with a cloud runner of its own; each runner start
  claimed the runner's machine anew and revoked the other queue's token,
  so both got "401 Unauthorized" in turn and nothing landed until the
  hub restarted.
