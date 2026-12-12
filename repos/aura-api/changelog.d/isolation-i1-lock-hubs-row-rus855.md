### Lock the `hubs` row (cloud isolation I1)

##### Changed

- `POST /v1/hub` keeps the `session_id` of the caller's zID token, never
  the body's, so a token of another session that echoes it gets 409
  `HUB_TAKEN`. A live hub changes, and `DELETE /v1/hub` retires one, only
  with a sign-in under 10 minutes old (`auth_time`, else `iat`); an older
  one gets 401 `FRESH_SIGN_IN_REQUIRED`. A heartbeat must come from the
  session that registered the hub.
- `aura-zauth` reads a token's `session_id`, `iat` and `auth_time`
  (`SignIn`, `Authenticator::check_sign_in`); `Identity::user` and
  `Authenticator::check` are unchanged.

##### Added

- `/health/ready` reports `role`: whether aura-api's database role obeys
  row-level security (`obeys_rls`, `bypasses_rls`, `unknown`). aura-api
  reads it once per process and logs an error when the role bypasses
  RLS; refusing such a role (`RlsPolicy::Refuse`) follows once
  production's role is confirmed.
