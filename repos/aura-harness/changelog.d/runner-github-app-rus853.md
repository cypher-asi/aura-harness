### The merge queue runner's own GitHub App

##### Security

- With `AURA_GITHUB_RUNNER_APP_ID` and
  `AURA_GITHUB_RUNNER_APP_PRIVATE_KEY_PATH` set, the cloud merge queue
  runner mints its tokens, and takes its git identity, from a GitHub App
  of its own; agents' tokens still come from `AURA_GITHUB_APP_*` only.
  GitHub then sees two bots, so a ruleset on `main` can let only the
  runner's App update it. The runner's App not installed on the
  repository stops the runner with the App's install link. Unset, the
  runner mints from the agents' App as before.
