### Where a user's hub is: `/v1/hub`

##### Added

- `GET`, `POST` and `DELETE /v1/hub` and `POST /v1/hub/heartbeat`: each
  user's hub (the desktop's or a cloud machine's), its domain, wire
  version and public key, so every device signed in with the same zID
  finds the same one. A live hub is replaced only by itself; another
  registration gets 409 `HUB_TAKEN` until it is retired, still
  activating, or 10 minutes past its last heartbeat. Kept as one
  `keyed_rows` row per user and org (table code 52).
