### Renamed GitHub repositories, verified by ID

##### Added

- **A renamed GitHub repository is refreshed once, verified by its GitHub
  ID.** Use **Info → Project → Edit repository**, or ask a channel member
  to call `refresh_repository`. The new name reaches the cloud agents'
  checkpoints and the merge queue runner, including entries already
  queued. The runner does not restart, entries are not requeued, and the
  project folder and its `origin` stay as they are. A name that belongs to
  another repository ID is refused. See `docs/repository-rename.md`.

##### Fixed

- The merge queue runner checks each push and GitHub call against the
  repository's ID, including after a resume, and refuses a push URL that
  points elsewhere. Checkpoints check the workspace's origin before
  pushing. A checkpoint whose push is refused for authentication retries
  once with the placement's own repository credential.
- Cloud machines no longer lose their GitHub credential after one refused
  push. Git's `store` helper used to erase the placeholder, and every
  later push then failed with "terminal prompts disabled".
