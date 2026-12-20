### Cloud members on managed machines can ship

##### Fixed

- `git_ship` on a managed cloud machine no longer ends in the merge queue as "commit ... is gone (was the branch force-pushed?)". Those machines have no `origin` and no GitHub credential, and the hub queued their ship without ever fetching the branch. `git_ship` there now asks the hub to publish the branch: the hub takes it from the machine's node, pushes it to `origin` from the user's computer with the user's own git credentials, and the ship is queued from `origin`.
- `git_ship` no longer reports a branch queued when nothing was pushed. On a cloud machine without `origin`, a ship the hub did not publish fails, saying the commit is kept, that nothing was queued and why. For a machine from before this, the hub refuses the queue entry instead and sends the agent an urgent notice.
- `git_start_task` works on a managed machine: with no `origin` and no local target branch, the task starts at the commit the hub seeded instead of failing with "'main' is not a commit".
- `/cloud pull` and bringing an agent back from a managed machine fetch its pinned branch through the node, instead of failing on a shell the managed fleet does not give the hub.

##### Added

- A cloud node serves `GET /v1/workspace/branch-bundle?branch=aura/...`: one of the agent's branches as a git bundle of its commits past what the hub seeded.

##### Changed

- This needs both the rebuilt desktop app and a machine launched after this landed. A managed machine's node is installed at launch and can't be updated in place.
