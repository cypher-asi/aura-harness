### The gateway bills zpay with its own zauth token

##### Changed

- Credit checks (`POST /v1/usage/check`) and debits (`POST /v1/usage`)
  go to zpay with the gateway's own zauth service token (audience
  `zpay`, identity `c6f4fde9-84f5-43c0-8080-d3ea50806d9c`) instead of
  the user's token, which zpay now refuses. The `user_id` in each body
  still names whose account is checked and billed. The gateway signs in
  with its machine key (zauth has no `client_credentials` grant), keeps
  one token in memory, renews it about 60 s before it expires, and
  retries once with a new token when zpay answers `401`.
- zpay refusing the gateway (`401` twice or `403`) is now
  `503 BILLING_UNAVAILABLE`, not `403 FORBIDDEN`: the user isn't at
  fault.

##### Added

- Settings `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY`
  (secret, never logged) and optional `ZAUTH_MACHINE_KEY_EPOCH`
  (README, Environment Variables). Without them the gateway still starts
  and paid requests answer `503 BILLING_UNAVAILABLE`. Setting only some
  of them, or a malformed one, stops startup with the setting named.
- `scripts/setup-aura-gateway-token.sh`: checks the gateway's zauth
  credential against zauth and zpay and prints the Vercel commands for
  the three settings.
