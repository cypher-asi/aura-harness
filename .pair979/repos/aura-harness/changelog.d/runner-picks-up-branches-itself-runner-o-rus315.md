### The merge queue runner finds pushes on GitHub by itself

##### Changed

- The cloud merge runner now lists the repo's `aura/*` branches on
  GitHub every 30 seconds while it holds the landing lease, and queues
  any new head that passes the PR scan's rules. It skips heads that are
  already on the target, heads committed more than 24 hours ago, and
  branches whose open PR is a draft. A push now reaches the queue even
  when the app on your computer is closed or asleep, or never sent the
  push. Before, the runner learned of a push only from the app, or from
  its 5-minute scan of open PRs, and `git_ship` opens no PR. The app
  still sends each push, so it is queued sooner and is credited to the
  agent that made it.
