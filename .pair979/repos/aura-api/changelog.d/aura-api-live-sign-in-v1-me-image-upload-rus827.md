### aura-api applies aura-db's schema itself

Live, every sign-in and `/v1/me` failed with 500 `DATABASE_ERROR`, and `/health/ready` said `"accounts": "find the user"`: the Neon database had none of aura-db's tables, and nothing in the deploy created them.

##### Fixed

- aura-api runs aura-db's migrations itself, once per process: the server before it serves (a schema that can't be applied stops it), a Vercel Function on an instance's first database request, so `/health` and uploads never wait on the database. A failure is retried on the next request; readiness then says `"accounts": "migrate"`.

##### Added

- `DATABASE_URL_UNPOOLED` (optional; Neon's integration sets it): the direct connection migrations run on. Without it, `DATABASE_URL` with Neon's `-pooler` taken out of the host. Migrations never go through the transaction-mode pooler, which can't keep the advisory lock that stops two instances applying one migration at once.
