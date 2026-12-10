# aura-api

The backend Aura API: one hosted service that holds Aura's server-side
settings (the database, Resend, Blob, zauth), checks a caller's ZID
sign-in (a zauth access token) itself, and serves their database requests
through aura-db. Devices hold no database credential; this service does.
It is the hosted data service of decision D12 in
[`repos/aura-harness/docs/postgres-migration.md`](../aura-harness/docs/postgres-migration.md).

It is **not** the desktop app's hub (the harness's local coordinator), and
it shares no code with it. It is called aura-api so the two can't be
confused.

A project of its own in the mono-repo (`docs/monorepo.md`, section
10.7c): its own Cargo workspace, `Cargo.lock`, `clippy.toml` and
changelog. Run `cargo` here (`cd repos/aura-api`).

It is deployed as a **Vercel Function** (Deploying on Vercel, below).
The same router also runs as a server of its own, for local work:

```sh
cp .env.example .env        # then fill in DATABASE_URL at least
cargo run --bin aura-api    # serves on :8080
cargo test                  # needs no Postgres and no zauth
```

| Part | What |
|---|---|
| `crates/aura-api` | The service: config, auth, database, Blob, routes, and `app::build`, which wires them for a host. |
| `crates/aura-api-vercel` | The bridge to Vercel's Rust runtime (`vercel_runtime`). |
| `api/aura-api-vercel.rs` | The Vercel Function itself: where Vercel looks for it. |
| `vercel.json` | Every path rewritten to that function; at most 60 s per request. |
| `public/` | The only static files Vercel serves (a `robots.txt`), so the sources are never published. |

## Routes

| Route | Auth | What |
|---|---|---|
| `GET /health` | none | Liveness: the process answers. Use it as the host's health check. |
| `GET /health/ready` | none | Readiness: 200 when the database answers and a sign-in's queries run (a read-only look-up of nobody, so aura-db's schema is there, applied first if it wasn't, and the role may use it), 5 s each; else 503: `{"status","database","accounts","uploads"}`. `accounts` is `ok` or the step that failed (like `find the user`, or `migrate: the database role can't create tables`), never the database's message. `uploads` is `configured` or `not configured` (Blob isn't called) and never changes the status. zauth isn't probed: see How a request is let in. |
| `POST /v1/sign-in` | bearer | The caller's account: `{zos_user_id, user_id, org_id}`. Makes the user and their personal org on first sign-in (D5); safe to repeat. |
| `GET /v1/me` | bearer | The same, read-only; 404 `NOT_FOUND` before the first sign-in. |
| `GET /v1/devices` | bearer | Every published device state: `{"devices":[{"device_id","state"}]}`. |
| `PUT /v1/devices/{device_id}` | bearer | Publish this device's state (a JSON object, at most 512 KiB). |
| `DELETE /v1/devices/{device_id}` | bearer | Forget the device and the commands waiting for it. |
| `GET /v1/devices/{device_id}/commands` | bearer | The commands waiting for it, by id: `{"commands":[{"command_id","command"}]}`. |
| `PUT /v1/devices/{device_id}/commands/{command_id}` | bearer | Leave a command (a JSON object, at most 16 KiB) for a device that has published; the same id again replaces it. At most 64 wait per device. |
| `DELETE /v1/devices/{device_id}/commands/{command_id}` | bearer | Take a command once applied. |
| `PUT /v1/uploads/{upload_id}/{name}` | bearer | Keep the body as the caller's upload in the private Blob store (Uploads, below). |
| `GET /v1/uploads/{upload_id}/{name}` | bearer | One of the caller's uploads, as bytes. |

Errors have aura-gateway's shape, `{"error":{"code","message"}}`:
`UNAUTHORIZED` (401), `AUTH_UNAVAILABLE` (503, zauth couldn't be asked
about the token), `NOT_FOUND` (404), `DATABASE_UNAVAILABLE` (503),
`DATABASE_ERROR` (500), the uploads codes below, and the device
relay's `INVALID_REQUEST` (400), `TOO_LARGE` (413) and
`TOO_MANY_COMMANDS` (429). Every request is bounded by
`AURA_API_REQUEST_TIMEOUT_SECS` (408 past it), and every body but an
upload's by 1 MiB. On Vercel, a request body over 4.5 MB is refused by
Vercel itself before aura-api runs: 413 with Vercel's
`FUNCTION_PAYLOAD_TOO_LARGE`, not aura-api's error shape.

## Uploads

The desktop app keeps the durable copy of each chat attachment here
(`repos/aura-harness/docs/attachments.md`). It holds no Blob token: it
calls these routes with the user's zauth access token, and this service
holds `BLOB_READ_WRITE_TOKEN`.

**`PUT /v1/uploads/{upload_id}/{name}`**, `Authorization: Bearer <zauth
token>`, the raw bytes as the body:

- `upload_id`: 1 to 40 of `0-9`, `a-f` and `-` (the app's
  `<unix ms>-<6 hex>`). `name` (percent-encoded in the path): 1 to 100
  bytes, one plain file name, with none of `/ \ < > : " | ? *`, no control
  characters, not starting with `.`, not ending with `.` or a space.
  Otherwise 400 `INVALID_UPLOAD`, as for an empty body.
- `Content-Type` (parameters and case ignored): `image/png`,
  `image/jpeg`, `image/gif` or `image/webp` for an image, at most 3.75 MiB
  (3,932,160 bytes), whose bytes must start with that format's signature;
  `application/octet-stream` for any other file, at most 4 MiB
  (4,194,304 bytes) on Vercel and 10 MiB as a server of its own. Any other
  type, or an image that isn't one, is 415 `UNSUPPORTED_MEDIA_TYPE`; over
  the limit is 413 `TOO_LARGE` (a `Content-Length` over it is refused
  before the body is read).
- 201 `{"upload_id","name","bytes","content_type"}`. An upload is never
  overwritten: a second `PUT` of the same id and name is refused by Blob
  (502 `BLOB_ERROR`).

**`GET /v1/uploads/{upload_id}/{name}`**, same header: 200 with the bytes
as `application/octet-stream` (`Cache-Control: private, no-store`,
`X-Content-Type-Options: nosniff`, `Content-Disposition: attachment`), or
404 `NOT_FOUND`.

**Whose.** Each upload is kept at the Blob pathname
`uploads/<owner>/<upload_id>/<name>`, the owner being the first 32 hex
digits of the SHA-256 of the caller's user id (`zos_user_id`). A caller can only
name their own uploads; another user's are 404.

**Errors of their own:** 503 `UPLOADS_UNAVAILABLE` without
`BLOB_READ_WRITE_TOKEN` (after the sign-in is checked: a caller without
one still gets 401), 502 `BLOB_ERROR` when Blob refuses or answers
wrongly, 504 `BLOB_TIMEOUT` past `AURA_API_BLOB_TIMEOUT_SECS`.

**Blob.** The private protocol of `@vercel/blob` 2.9.0 (API version 13),
as the app used it before: a `PUT` to `https://vercel.com/api/blob/`
with the pathname, private access, no overwrite and no random suffix,
confirmed by its receipt; a `GET` from
`https://<store id>.private.blob.vercel-storage.com/<pathname>`. Both
send the token as a bearer header marked sensitive, follow no redirect,
and read every body with a bound. Logs carry the upload id, the size and,
for a refusal, Vercel's status and error code: never the token, a body
or the bytes.

## The device relay

How the phone app sees and drives the coordinator a desktop runs
(`repos/aura-harness/docs/native-app.md`). A desktop publishes its state
(its channels and their recent chat) under its device id every few
seconds while it changes; a phone lists every published state, and
leaves commands (send a message, answer an approval) under a desktop's
id; the desktop takes each one, applies it and deletes it. Ids are UUIDs;
clients use UUIDv7 for commands so they wait oldest first. aura-api checks
only a body's size and that it is a JSON object: the wire types are the
harness's `aura-relay` crate.

The rows are aura-db's `keyed_rows`, so there is no migration: table 50
(`device_states`, keyed by the device id) and 51 (`device_commands`, keyed
by the device id, then the command id), all written by aura-api as one
writer (`devices::RELAY_WRITER`). Bodies are stored as sent, under TLS,
row-level security and the database's encryption at rest; once the
per-org data key exists (postgres-migration.md, section 6), devices seal
them and aura-api stays as it is.

## How a request is let in

Sign-in is ZID's: the caller sends a **zauth** access token
(`https://zauth.zero.tech`), and aura-api checks it itself. It holds no
secret for it and calls no gateway.

1. The client sends its zauth access token as
   `Authorization: Bearer <token>`. zauth issues it at sign-in (email,
   wallet, OAuth or machine key): an EdDSA (Ed25519) JWT that lives 15
   minutes, with a `kid` like `key_epoch_1`, `iss`, `aud` (a list), `sub`
   (the ZID identity id), `exp`, `nbf`, `iat`, `jti` and `session_id`.
2. **Locally**, aura-api accepts only `alg` `EdDSA` with a `kid`, checks
   the signature with that key from zauth's
   `GET /.well-known/jwks.json` (kept `ZAUTH_JWKS_CACHE_SECS`, 600 s; a
   `kid` not among them fetches the keys again, at most every 5 s, so a
   rotated key is picked up), and requires `iss` = `ZAUTH_ISSUER`, `aud`
   to include `ZAUTH_AUDIENCE`, and `exp` and `nbf` current (60 s of
   clock skew). A forged, foreign or expired token is refused here
   without a call.
3. **With zauth**, it then calls `POST /v1/auth/introspect` with the
   caller's own token as both the bearer and the body (`{"token": ...}`;
   zauth takes no client secret, and refuses the call without the
   bearer). Only `"active": true` for the same identity is accepted, so
   a session that was signed out or a device that was removed is refused
   within a minute instead of at the token's expiry.
4. aura-api remembers an accepted token for `AURA_API_AUTH_CACHE_SECS`
   (60 s by default, 300 s at most), keyed by the token's SHA-256, never
   the token, so a burst of requests introspects once. Refusals and
   zauth failures are not remembered.
5. The route runs as that user. Database calls go through aura-db, whose
   tenant scoping and row-level security apply (section 2.5 of the
   migration doc).

A refused token is 401 `UNAUTHORIZED`; zauth not answering (keys or
introspection, within `ZAUTH_TIMEOUT_SECS`) is 503 `AUTH_UNAVAILABLE`,
never 401, so a client doesn't sign the user out over an outage. Once
the keys are fetched, tokens under them are still checked locally while
zauth's key endpoint is down.

The id that keys a user's personal org is the token's `sub`, the ZID
**identity id** (a UUID). The API and aura-db still call it
`zos_user_id`. It is not the zOS user id the desktop app signed in with
before (`Owner::Zos { user_id }`, from `zosapi.zero.tech`): an org made
under a zOS id isn't found under a ZID identity id.

## Configuration

`src/config/` reads every variable once at start; `.env.example` lists
them all by name (a test keeps it complete). Nothing secret is ever
logged or put in an error: secrets are a `Secret` type whose `Debug` is
redacted, and aura-db shows the database URL without its user and
password.

| Variable | Required | Default | What |
|---|---|---|---|
| `PORT` | no | `8080` | Port to listen on, on all interfaces. The server only; Vercel ignores it. |
| `AURA_API_LISTEN` | no | | A full `address:port` instead of `PORT`. The server only. |
| `AURA_API_REQUEST_TIMEOUT_SECS` | no | `30` | Longest one request may take (1 to 600). |
| `DATABASE_URL` | **yes** | | The Postgres connection string, read by aura-db. Neon's, as its Vercel integration sets it, works as given (Deploying on Vercel). Use the app role, not a superuser or `BYPASSRLS` role. |
| `AURA_DB_MAX_CONNECTIONS`, `AURA_DB_MIN_CONNECTIONS` | no | `10`, `0` | Pool size, per running instance. |
| `AURA_DB_CONNECT_TIMEOUT_SECS`, `AURA_DB_ACQUIRE_TIMEOUT_SECS`, `AURA_DB_IDLE_TIMEOUT_SECS` | no | `10`, `10`, `600` | Pool timeouts. |
| `AURA_DB_STATEMENT_TIMEOUT_MS` | no | `30000` | Longest one statement runs. |
| `ZAUTH_URL` | no | `https://zauth.zero.tech` | zauth's origin: its keys and introspection. HTTPS, or `http` for localhost only. |
| `ZAUTH_ISSUER` | no | `https://zid.zero.tech` | The `iss` a token must carry: zauth's `JWT_ISSUER`, as its live tokens show. |
| `ZAUTH_AUDIENCE` | no | `zero-vault` | An audience a token must name: zauth's `JWT_AUDIENCE`, as its live tokens show. |
| `ZAUTH_TIMEOUT_SECS` | no | `10` | Longest a call to zauth takes (1 to 120). |
| `ZAUTH_JWKS_CACHE_SECS` | no | `600` | How long zauth's keys are kept before they are fetched again (60 to 3600). |
| `AURA_API_AUTH_CACHE_SECS` | no | `60` | How long an accepted token is trusted without introspecting again (0 to 300). |
| `CORS_ORIGINS` | no | none | Comma-separated browser origins allowed to call. Unset sends no CORS headers. |
| `RESEND_API_KEY`, `RESEND_FROM` | no | | Resend, for email. Both or neither. No route sends email yet. |
| `BLOB_READ_WRITE_TOKEN` | no | | The private Vercel Blob store's read-write token, `vercel_blob_rw_<store id>_<secret>` (any other form is refused at start). Without it the uploads routes answer 503. |
| `AURA_API_BLOB_TIMEOUT_SECS` | no | `30` | Longest one call to Blob takes (1 to 300); 504 `BLOB_TIMEOUT` past it. |
| `RUST_LOG` | no | `info` | Log filter. |

## Deploying on Vercel

aura-api runs as one Vercel Function on Vercel's Rust runtime (beta, on
Fluid compute). `vercel.json` rewrites every path to
`api/aura-api-vercel.rs`, which serves every route in Routes (`/health`,
`/health/ready`, `/v1/sign-in`, `/v1/me`, the device relay's
`/v1/devices...` and the uploads routes) with the same router as the
server. Vercel builds it
from source with `cargo build --release --bin aura-api-vercel`, using
the toolchain the repo's `rust-toolchain.toml` pins.

### Set up the 'aura prod' project

1. **Settings, Build and Deployment:**
   - Root Directory: `repos/aura-api`.
   - "Include files outside the root directory in the Build Step": on.
     The build needs `repos/aura-db`, a path dependency, and the top's
     `rust-toolchain.toml`.
   - Framework Preset: Other. Leave the Build, Output and Install
     commands at their defaults (off). `public/` is the output folder,
     so Vercel publishes only its `robots.txt`, never the sources.
2. **Settings, Functions:** keep Fluid compute on (the default; the Rust
   runtime needs it). `vercel.json` sets 60 s per request.
3. **Environment variables**, for Production and Preview:

   | Variable | Where it comes from | What |
   |---|---|---|
   | `DATABASE_URL` | Neon's integration, already set | Used as given. |
   | `BLOB_READ_WRITE_TOKEN` | **Missing.** Storage, Create, Blob, with **private** access, connected to 'aura prod' for Production and Preview, sets it. | Without it the uploads routes answer 503 `UPLOADS_UNAVAILABLE`. |
   | `ZAUTH_URL`, `ZAUTH_ISSUER`, `ZAUTH_AUDIENCE` | Optional | Only for another zauth than `https://zauth.zero.tech`, or if it changes its issuer or audience. None is secret. |
   | `CORS_ORIGINS` | Optional | Only for a browser client. |
   | `AURA_API_REQUEST_TIMEOUT_SECS`, `AURA_API_BLOB_TIMEOUT_SECS`, `AURA_API_AUTH_CACHE_SECS`, `ZAUTH_TIMEOUT_SECS`, `ZAUTH_JWKS_CACHE_SECS`, `AURA_DB_*`, `RUST_LOG`, `RESEND_API_KEY` with `RESEND_FROM` | Optional | As in Configuration. Keep the request timeout under the function's 60 s. |

4. **Deploy:** push to the production branch of the connected repo, or
   run `vercel deploy --prod` from the repo's top folder.
5. **Check:** `GET https://<domain>/health` answers 200 and
   `GET https://<domain>/health/ready` answers 200 once the database
   answers and holds aura-db's schema, which aura-api applies itself
   (Decisions, "Migrations on first use"). `"accounts": "migrate: the
   database role can't create tables"` means the role in
   `DATABASE_URL` may not: run `aura db migrate` as the database's owner
   once, or give that role CREATE on the schema. Then check sign-in and
   uploads (below).
6. **The address:** Settings, Domains shows the production domain.
   `aura-prod.vercel.app` and `aura-api.vercel.app` belong to other
   accounts, so it is another `*.vercel.app` or a custom domain. The
   desktop app has no default for it: set `AURA_API_URL` to it
   (`https://<domain>`, no path) in each desktop's `~/.aura/.env`. Until
   then, attachments stay on that computer.

### Neon's variables

| Variable | Used |
|---|---|
| `DATABASE_URL` | **Yes**, exactly as Neon sets it. |
| `PGUSER`, `PGPASSWORD`, `POSTGRES_HOST`, `POSTGRES_USER` | No: they repeat parts of `DATABASE_URL`. |
| `NEON_AI_GATEWAY_*`, `AWS_ENDPOINT_URL_S3` | No. |

Neon's `DATABASE_URL` is its pooled connection (a `-pooler` host,
PgBouncer in transaction mode) with `sslmode=require`, which suits a
function: many short-lived instances share Neon's pool. aura-api
connects over TLS and signs in with SCRAM. sqlx ignores
`channel_binding=require` and says so once per cold start
(`ignoring unrecognized connect parameter`). aura-db sets each request's
tenant inside its transaction, which is safe behind a transaction-mode
pooler. Each instance keeps at most `AURA_DB_MAX_CONNECTIONS` (10) and
opens none until a route needs one.

### What must be in place

- **zauth:** `https://zauth.zero.tech` (or `ZAUTH_URL`) serving
  `/.well-known/jwks.json` and `POST /v1/auth/introspect`. Without it
  every signed-in request answers 503 `AUTH_UNAVAILABLE`.
- **The schema:** `/v1/sign-in`, `/v1/me` and the device relay read and
  write aura-db's tables in that database. aura-api applies aura-db's
  migrations itself the first time a request needs the database, so the
  role in `DATABASE_URL` must be able to create tables until they exist
  (Neon's default owner role can).

### Limits on Vercel

- **Files:** at most 4 MiB, against the app's 10 MiB. Vercel refuses
  request bodies over 4.5 MB before the function runs, and its 20 MiB
  beta is for Node.js, Python and Bun only. A bigger file stays on the
  user's computer, and the message still goes (Decisions).
- **Images:** 3.75 MiB, as everywhere.
- **Time:** 60 s per request (`vercel.json`), within
  `AURA_API_REQUEST_TIMEOUT_SECS` (30 s).

### Running it as Vercel does, locally

`vercel dev` from the repo's top folder, once it is linked to the
project (`vercel link`, then `vercel env pull`), builds and runs the
function. Without a Vercel login, run the binary the way `vercel dev`
starts it:

```sh
cargo build --bin aura-api-vercel
VERCEL_DEV=1 VERCEL_DEV_PORT=3000 DATABASE_URL=... ./target/debug/aura-api-vercel
curl http://127.0.0.1:3000/health
```

`vercel build` (with the project settings above) shows what Vercel will
deploy: one function, `api/aura-api-vercel`, and `robots.txt`.

### Checking uploads live

With a zauth access token in `$TOKEN` (from signing in to zauth; it
lasts 15 minutes):

```sh
API=https://<your deployment's domain>
ID=1764590000000-abc123
printf '\x89PNG\r\n\x1a\nlive-check' > /tmp/check.png
curl -sS -X PUT "$API/v1/uploads/$ID/check.png" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: image/png' --data-binary @/tmp/check.png        # 201
curl -sS "$API/v1/uploads/$ID/check.png" -H "Authorization: Bearer $TOKEN" | cmp - /tmp/check.png
curl -sS -o /dev/null -w '%{http_code}\n' "$API/v1/uploads/$ID/check.png"   # 401
```

Then in the Vercel dashboard (Storage, the Blob store) the object is under
`uploads/<owner>/1764590000000-abc123/check.png`; delete it there. A 503
`UPLOADS_UNAVAILABLE` means the token isn't set, 502 `BLOB_ERROR` that
Blob refused it (the log names Vercel's status and code), 503
`AUTH_UNAVAILABLE` that zauth couldn't be asked about the token.

## Decisions

Choices made when this was built; each can be changed.

- **Name.** aura-api, not aura-hub, so it is never confused with the
  desktop app's hub.
- **Sign-in is zauth's, checked here.** aura-api checks zauth access
  tokens itself, with no gateway in between and no secret: the
  signature, issuer, audience and expiry locally against zauth's
  published keys, then zauth's introspection for the session, cached a
  minute. Local alone would leave a signed-out session working for up to
  15 minutes; introspection alone would send every forged token to
  zauth. z-billing's check doesn't fit: it expects RS256 tokens with
  audience `z-billing` from `zid.zero.tech`, and zauth signs EdDSA for
  `zero-vault`. aura-gateway's `GET /v1/auth/me` (the previous check)
  is gone. The JWT is checked with `ed25519-dalek` and `base64`, not
  `jsonwebtoken`, whose pure-Rust backend pulls in `rsa`
  (RUSTSEC-2023-0071) and whose other one needs aws-lc's C build.
- **Readiness is the database.** zauth isn't probed: the keys are
  cached, and a zauth outage already answers 503 per request.
- **Migrations on first use.** Nobody had the deployment's
  `DATABASE_URL` to run `aura db migrate`, so aura-api brings the schema
  up to date itself with the URL Vercel gives it: the first request on
  each instance that needs the database runs aura-db's
  `migrate_serialized`, and `/health` and uploads never wait for it.
  - It first reads `_sqlx_migrations`; when every migration is there
    with its checksum it is done, with no lock and no DDL, so an
    up-to-date database needs no CREATE privilege.
  - Otherwise one transaction takes `pg_advisory_xact_lock`, applies
    only what is missing and commits. Concurrent cold starts wait on the
    lock (bounded by the statement timeout) and then find nothing left.
    A transaction-scoped lock is used, not sqlx's session lock, because
    Neon's `-pooler` URL is PgBouncer in transaction mode, where a
    session lock can be released on another server connection and leak.
  - Only aura-db's own migrations run, recorded as `aura db migrate`
    records them, so either can follow the other; a migration changed
    after it was applied is an error, never rewritten. A failure rolls
    the whole run back and is retried on the next request.
  - A role that can't create tables makes readiness say `"accounts":
    "migrate: the database role can't create tables"`, and nothing of
    the database's message; the user then runs `aura db migrate` as the
    owner, or grants CREATE. A role that can't even read
    `_sqlx_migrations` is taken to be a least-privilege one whose
    owner keeps the schema up to date.
- **Vercel, on its Rust runtime.** One function serves every route
  through the same axum router the server uses, so nothing is ported to
  another language. The runtime is in beta on Vercel; the server binary
  stays, so leaving Vercel is a build command, not a rewrite.
- **4 MiB files on Vercel.** Vercel Functions take request bodies of at
  most 4.5 MB (its 20 MiB beta is for Node.js, Python and Bun only), so
  the app's 10 MiB per file can't reach aura-api there. Files are capped
  at 4 MiB, under that and under the 4.5 MB cap on a response, with
  aura-api's own `TOO_LARGE`; images (3.75 MiB) are unchanged. A bigger
  file stays on the user's computer, and the chat message still goes,
  from the local copy. If 10 MiB matters, the next step is uploads
  straight from the app to Blob with a short-lived client token that
  aura-api issues.
- **A lazy pool on Vercel.** A cold start opens no database connection;
  the first query that needs one does. `/health` and the uploads routes
  answer while the database is down, and a database that can't be
  reached is 503 `DATABASE_UNAVAILABLE` within
  `AURA_DB_ACQUIRE_TIMEOUT_SECS`. Each connection is checked before use,
  so one left idle while the instance was frozen is replaced.
- **No default address on the desktop.** The deployment's domain can't
  be known before it exists, and a guessed `*.vercel.app` may be someone
  else's, which would be sent the user's sign-in token. So the app calls
  aura-api only when `AURA_API_URL` is set.
- **Liveness vs readiness.** `/health` checks nothing else, so a database
  outage doesn't make the host restart the service in a loop;
  `/health/ready` is for monitors.
- **CORS closed by default.** The desktop app isn't a browser; a web
  client's origin is added to `CORS_ORIGINS` when there is one.
- **No `cargo hakari`.** Like aura-db and zui, it has no `workspace-hack`;
  its versions follow the harness's lockfile.
- **Uploads per user, by path.** `PUT`/`GET /v1/uploads/{upload_id}/{name}`
  keeps the app's own ids and names, so its `AttachmentRef`s need no
  mapping; the owner hash in the Blob key keeps users apart without a
  database row per upload. Stored objects are always
  `application/octet-stream` in a private store and served as an
  attachment, so no upload is ever rendered by a browser.
- **One crate.** Config, auth, database and routes are modules of
  `crates/aura-api`; it splits into crates when a second binary needs a
  part.

## Where it came from

PR #791 ("Share coordinator state across desktop and the native
Rust/wgpu iOS app") had a backend part, the `aura-account` crate's
directory mode: one HTTPS origin that checks a zOS token, finds the
user's personal org in Postgres with aura-db, and routes their requests.

- **Kept:** that flow (verify the bearer, resolve the tenant in Postgres
  through aura-db); the `Identity` trait, so tests stub the identity
  service; the short cache of fingerprints of accepted tokens; mapping
  identity failures to 401 and upstream failures to 5xx.
- **Changed:** the token is a zauth one, checked locally and by zauth's
  introspection, instead of zOS `/api/users/current`; it is a standalone project rather than a
  harness crate on `aura-app`; config is one typed module; the personal
  org is made on first sign-in (`POST /v1/sign-in`) as well as found.
- **Dropped:** the per-account owner hub (a harness session served over
  HTTP, its command journal, projection and placement), the static
  org-to-hub routing file, and the iOS app, `aura-client`, wgpu and
  desktop changes. Those are client and harness work.

## Next

- **Email:** a Resend client on `config::ResendConfig` when a route needs
  to send mail.
