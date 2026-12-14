### ZID sign-ins accepted; zpay billed with the user's own token

##### Added

- zauth access tokens, the ZID sign-in the harness sends, are accepted:
  EdDSA, checked against `<ZAUTH_URL>/.well-known/jwks.json`, with `iss`
  `ZAUTH_ISSUER`, an `aud` naming `ZAUTH_AUDIENCE` and the billed ZID
  identity in `sub`. The three default to zauth's production values
  (`https://zauth.zero.tech`, `https://zid.zero.tech`, `zero-vault`), so
  nothing needs setting. aura-api gateway tokens, Auth0 and zOS tokens
  still work.

##### Changed

- Credit checks and usage debits go to zpay with the caller's own
  `Authorization: Bearer` token instead of a service key: no
  `X-API-Key`, no `X-Service-Name`. zpay refusing that token on a credit
  check is `403 FORBIDDEN`; zpay down stays `503 BILLING_UNAVAILABLE`.
  Each zpay check or debit has 10 seconds.

##### Removed

- `ZPAY_API_KEY`. The gateway no longer needs it to start; one still set
  is ignored with a warning, so delete it from the Vercel project.
