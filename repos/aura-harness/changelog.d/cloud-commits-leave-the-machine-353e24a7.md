### Cloud members on managed machines can ship

##### Fixed

- `git_ship` on a managed cloud machine no longer ends in the merge queue as "commit ... is gone (was the branch force-pushed?)". Those machines have no `origin` and no GitHub credential, and the hub queued their ship without ever fetching the branch. The hub now takes the shipped branch from the machine's node, pushes it to `origin` from the user's computer with the user's own git credentials, and queues it from there. When it can't, nothing is queued and the agent's chat says why.
- `/cloud pull` and bringing an agent back from a managed machine fetch its pinned branch through the node, instead of failing on a shell the managed fleet does not give the hub.

##### Added

- A cloud node serves `GET /v1/workspace/branch-bundle?branch=aura/...`: one of the agent's branches as a git bundle of its commits past what the hub seeded.

##### Changed

- This needs both the rebuilt desktop app and a node that has the new route. A managed machine's node is installed at launch, so members on machines made before this must be placed on a new machine; get their unshipped commits off first, since a new machine does not carry them over.
