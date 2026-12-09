### aura-api on Vercel

aura-api deploys as one Vercel Function on Vercel's Rust runtime, serving every route with the same router as the server, and works with Neon's `DATABASE_URL` as its Vercel integration sets it. Render is no longer where it is deployed.

##### Added

- `api/aura-api-vercel.rs` (crate `aura-api-vercel`, on `vercel_runtime` 2.4), `vercel.json` (every path to that function, 60 s per request), `.vercelignore`, and `public/robots.txt`, so Vercel publishes no source file.
- `app::build(config, Host)` wires the service for `Host::Server` (the `aura-api` binary) or `Host::Vercel`.
- README: the Vercel deploy steps for the project, which of Neon's variables are used (only `DATABASE_URL`), and what is still missing (`BLOB_READ_WRITE_TOKEN`).

##### Changed

- As a Vercel Function, a file upload may be at most 4 MiB (images stay at 3.75 MiB): Vercel refuses request bodies over 4.5 MB before the function runs. The server still takes 10 MiB.
- As a Vercel Function, the database pool opens no connection at start: `/health` and the uploads routes answer while the database is down, and a database out of reach is 503 `DATABASE_UNAVAILABLE`, not 500.
- `AURA_GATEWAY_URL` defaults to `https://aura-router.onrender.com`, the desktop app's gateway, instead of `https://router.aura.ai`, which doesn't resolve.

##### Removed

- The Render deploy instructions and the schema-migration step from the deploy docs.
