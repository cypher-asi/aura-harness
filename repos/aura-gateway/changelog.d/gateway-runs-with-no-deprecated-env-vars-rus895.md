### The gateway starts with no environment variables

##### Changed

- No setting is required: the gateway (server and Vercel function)
  starts and `/health` answers with an empty environment. Provider keys,
  `ANTHROPIC_API_KEY` included, are optional; a model whose provider has
  no key answers `400` "<provider> provider not configured", before any
  credit check.

##### Removed

- Auth0 sign-in (`AUTH0_DOMAIN`, `AUTH0_AUDIENCE`): RS256 tokens are
  refused.
- The cookie secret (`AUTH_COOKIE_SECRET`): self-signed HS256 zOS tokens
  are refused. Sign in with zID (zauth); aura-api gateway tokens still
  work.
- `INTERNAL_SERVICE_TOKEN` and its `X-Internal-Token` check, which no
  route used. Delete all five from the Vercel project.
