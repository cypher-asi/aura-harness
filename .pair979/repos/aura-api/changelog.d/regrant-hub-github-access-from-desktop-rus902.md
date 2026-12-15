### Hub clients pick up a renewed grant at once

##### Changed

- `aura-hub-client`: `HubApi` exchanges its hub token again once when a
  call is refused for a missing scope (403 `INSUFFICIENT_SCOPE`), so a
  grant its user renewed (`POST /v1/hub/grants/{id}/extend`, which adds
  `hub:github`) takes effect on the next call instead of when the held
  token expires.
