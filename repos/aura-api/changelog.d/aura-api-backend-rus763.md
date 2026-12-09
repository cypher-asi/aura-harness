### The backend Aura API

aura-api is a new hosted service that keeps the database and service credentials off devices: it checks a caller's Aura sign-in through aura-gateway and answers their account requests from Postgres.

##### Added

- `POST /v1/sign-in` returns the caller's account and personal org, creating them on first sign-in; `GET /v1/me` reads them.
- `GET /health` for liveness and `GET /health/ready` for the database and the gateway.
- One config module for the database, aura-gateway, auth, Resend and Blob, with every variable named in `.env.example`.
