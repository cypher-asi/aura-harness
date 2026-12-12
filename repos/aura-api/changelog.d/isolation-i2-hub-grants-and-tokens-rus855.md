### Hub grants and hub tokens (cloud isolation I2)

##### Added

- A hub can call aura-api without a zID session or any service key.
  The user's device grants the hub's own Ed25519 key with a sign-in
  under 10 minutes old: `POST /v1/hub/grants`, kept 90 days. Any of the
  user's sign-ins can read, extend or revoke the grant through
  `GET`, `POST .../extend` and `DELETE /v1/hub/grants/{hub_id}`.
- The hub exchanges an assertion it signs at `POST /v1/hub/token` for a
  15-minute hub token. The token is an EdDSA `at+jwt` bound to the hub's
  key (`cnf.jkt`) and is used with a DPoP proof on every request. It is
  signed with `AURA_API_HUB_SIGNING_KEY` and published at
  `/.well-known/jwks.json`. Without the key, the exchange answers 503.
- `POST /v1/hub/heartbeat` takes a hub token with scope `hub:self`, for
  the hub's own id only, and may move an activating hub to `active`.
  Every other route refuses a hub token: Notes, uploads, the device
  relay, sign-in, registering a hub and grants.
- aura-api checks a hub's grant and `hubs` row at most once a minute,
  so a revoked grant or a retired hub stops the hub within 60 seconds.
  It writes audit rows for grant changes and token exchanges, and spends
  each assertion `jti` once (`keyed_rows` codes 53 to 55).
- New settings: `AURA_API_ORIGIN` (default `https://api.aura.ai`) and
  `AURA_API_HUB_SIGNING_KEY`.
