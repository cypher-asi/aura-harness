### An agent's first commit on main reaches an empty repo

##### Fixed

- `git_ship` no longer refuses an agent's first commit on `main` when
  the project's GitHub repo is empty, which left the user to push it by
  hand. While origin has neither that branch nor the queue's target,
  `git_ship` moves the work (committed and uncommitted) to the agent's
  own `aura/<task>-<code>` branch and ships that, and the merge queue
  creates `main` from it after its checks. A repo whose origin already
  has `main` refuses shipping or pushing `main` exactly as before. See
  `docs/target-branch.md`, "A repo with no main yet", for why the queue,
  not `git_ship`, makes the first `main`.
