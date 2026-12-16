### The coordinator replaces a stuck member's cloud machine

##### Added

- Channel coordinators get `cloud_replace`, which destroys a member's
  stuck cloud machine and starts the member on a fresh one in one step,
  keeping its id, records, owed reports and project. Before, only the
  user could, with `/cloud destroy` twice and then `/cloud`. It refuses a
  member of another channel, one that isn't on a cloud machine, one that
  is working, starting or moving, and one replaced in the last hour.
- A replace first reads the machine's uncommitted files and unpushed
  commits from its shell, even when its node refuses connections. If it
  finds work, or can't read the machine, it refuses unless the call
  passes `accept_loss: true`, and returns the list for the coordinator
  to show the user.
- Every replace shows "Machine replaced by <coordinator>: <reason>" in
  the member's chat and on its row, and is posted to the channel.
- `cloud_status` shows a member's machine: its state, whether its shell
  answers, its free disk and the work on it that a replace would lose.
