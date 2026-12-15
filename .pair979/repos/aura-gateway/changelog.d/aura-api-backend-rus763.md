### aura-api can check a sign-in through the gateway

##### Added

- `GET /v1/auth/me`: `{"user_id": ...}` for the caller's bearer token,
  sent with `cache-control: no-store`; a missing or invalid token is the
  usual `401 UNAUTHORIZED` (`docs/api.md`, `GET /v1/auth/me`). aura-api
  (`repos/aura-api`) checks its callers' zOS sign-ins here, so it holds
  no JWT secrets.
