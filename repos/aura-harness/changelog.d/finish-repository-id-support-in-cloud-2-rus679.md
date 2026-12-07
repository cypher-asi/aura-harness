### Agents record a renamed repository's ID themselves

##### Changed

- A channel member's `refresh_repository` now records the repository's
  GitHub ID itself, also for projects placed before IDs were kept. Nobody
  has to look it up in Info → Project first. The ID is taken from what
  GitHub reports: the App's token grant for the new name, and GitHub's
  rename redirect from the project's old name to that same repository. An
  ID the agent or the user gives (`repository_id`, optional) is only
  compared with it. A new name GitHub doesn't confirm, or one that would
  replace a recorded ID, is refused. See `docs/repository-rename.md`.
