### The gateway takes aura-api's gateway tokens

##### Added

- Model calls from a cloud hub's members, which hold no zID token, are
  authenticated with aura-api's gateway tokens: EdDSA JWTs checked
  against aura-api's `/.well-known/jwks.json`, with `iss` aura-api's
  origin, `aud` `aura-gateway` and the billed user in `sub`. Wrong
  audiences (aura-api's own hub tokens included), other issuers, expired
  tokens and bad signatures are refused. zID tokens work as before.
- `AURA_API_ORIGIN` names aura-api (default `https://api.aura.ai`).

##### Changed

- Key sets are fetched with a 10-second timeout, one fetch at a time, and
  a token naming an unknown key id fetches again at most every ten
  seconds instead of on every request.
