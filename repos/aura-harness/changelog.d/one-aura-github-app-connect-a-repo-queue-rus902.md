### One Aura GitHub App: connect a repo, the queue lands with it

##### Added

- `/github connect` links your GitHub account to Aura through Aura's one
  GitHub App: it posts GitHub's install and authorize links, and says
  which repositories are connected once you press Connect on aura-api's
  page. `/github` shows the link and `/github disconnect` removes it.
- `/github protect [branch]` has aura-api protect the channel's
  repository so only the merge queue lands on it: a ruleset requiring the
  `aura/merge-queue` status from the Aura App, blocking force pushes and
  deletions, with no bypass actor. Without the App's Administration
  permission it names the one step to take by hand.
- Hubs mint GitHub tokens through aura-api (`ApiRepoTokens`), with the
  zID sign-in on this computer or the hub token on a cloud hub, so nobody
  creates an App, a key or a variable. `AURA_GITHUB_APP_*` stays for a
  self-hosted App.

##### Changed

- The merge queue runner's token also asks Commit statuses write. On a
  target that requires `aura/merge-queue`, the queue pushes its tested
  merge to `aura-merge-queue/<target>`, posts the status, then lands it;
  a status that can't be posted holds the queue instead of a refused
  push.

##### Removed

- The merge queue runner's own GitHub App (`AURA_GITHUB_RUNNER_APP_ID`,
  `AURA_GITHUB_RUNNER_APP_PRIVATE_KEY_PATH`): the required status fences
  the target with the one App (`docs/configuration.md`, "Only the merge
  queue lands on `main`").
