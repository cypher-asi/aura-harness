### Cloud hubs made by aura-api in one boxd account

##### Added

- `POST`, `GET` and `DELETE /v1/hub/cloud`: aura-api makes the caller's
  cloud hub in Aura's central boxd account with its own `BOXD_API_KEY`,
  driven by the desktop's polls (each request runs steps for about
  18 s). One hub per user, at most 3 attempts a day, given up after
  20 minutes; a failed attempt destroys its machine, deletes the hub's
  keys, revokes its grant and retires its `hubs` row. The hub's own
  `org`-kind key is handed over only after the fence check shows it
  can't reach the hub's machine.
- A small boxd gRPC client (`cloud_hubs::grpc`), compiled from the
  harness's vendored `api.proto`.
- New variables: `BOXD_API_KEY` (required for cloud hubs), and optional
  `BOXD_ORG`, `BOXD_BASE_URL`, `AURA_HUB_BUILD_URL` and
  `AURA_HUB_BUILD_SHA256`.
- `aura-hub-client`: `DeviceApi::make_cloud_hub`, `cloud_hub` and
  `destroy_cloud_hub`.
