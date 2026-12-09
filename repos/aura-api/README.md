# aura-api

The backend Aura API: one hosted service that holds Aura's server-side
settings (the database, Resend, Blob, the gateway), checks a caller's
zOS sign-in through aura-gateway, and serves their database requests
through aura-db. Devices hold no database credential; this service does.
It is the hosted data service of decision D12 in
[`repos/aura-harness/docs/postgres-migration.md`](../aura-harness/docs/postgres-migration.md).

It is **not** the desktop app's hub (the harness's local coordinator), and
it shares no code with it. It is called aura-api so the two can't be
confused.

A project of its own in the mono-repo (`docs/monorepo.md`, section
10.7c): its own Cargo workspace, `Cargo.lock`, `clippy.toml` and
changelog. Run `cargo` here (`cd repos/aura-api`).

```sh
cp .env.example .env        # then fill in DATABASE_URL at least
cargo run                   # serves on :8080
cargo test                  # needs no Postgres and no gateway
```

## Routes

| Route | Auth | What |
|---|---|---|
| `GET /health` | none | Liveness: the process answers. Use it as the host's health check. |
| `GET /health/ready` | none | Readiness: 200 when the database and the gateway both answer (5 s each), else 503 with which one is down. |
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
`UNAUTHORIZED` (401), `AUTH_UNAVAILABLE` (503, the gateway couldn't
check the token), `NOT_FOUND` (404), `DATABASE_UNAVAILABLE` (503),
`DATABASE_ERROR` (500), the uploads codes below, and the device
relay's `INVALID_REQUEST` (400), `TOO_LARGE` (413) and
`TOO_MANY_COMMANDS` (429). Every request is bounded by
`AURA_API_REQUEST_TIMEOUT_SECS` (408 past it), and every body but an
upload's by 1 MiB.

## Uploads

The desktop app keeps the durable copy of each chat attachment here
(`repos/aura-harness/docs/attachments.md`). It holds no Blob token: it
calls these routes with the user's zOS access token, and this service
holds `BLOB_READ_WRITE_TOKEN`.

**`PUT /v1/uploads/{upload_id}/{name}`**, `Authorization: Bearer <zOS
token>`, the raw bytes as the body:

- `upload_id`: 1 to 40 of `0-9`, `a-f` and `-` (the app's
  `<unix ms>-<6 hex>`). `name` (percent-encoded in the path): 1 to 100
  bytes, one plain file name, with none of `/ \ < > : " | ? *`, no control
  characters, not starting with `.`, not ending with `.` or a space.
  Otherwise 400 `INVALID_UPLOAD`, as for an empty body.
- `Content-Type` (parameters and case ignored): `image/png`,
  `image/jpeg`, `image/gif` or `image/webp` for an image, at most 3.75 MiB
  (3,932,160 bytes), whose bytes must start with that format's signature;
  `application/octet-stream` for any other file, at most 10 MiB. Any other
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
digits of the SHA-256 of the caller's zOS user id. A caller can only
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

1. The client sends the zOS access token the desktop app already holds,
   as `Authorization: Bearer <token>`.
2. aura-api asks aura-gateway `GET /v1/auth/me` with the same header. The
   gateway validates the token exactly as it does for model calls (Auth0
   RS256 or the zOS HS256 secret) and answers `{"user_id": "<zOS id>"}`.
3. aura-api remembers the answer for `AURA_API_AUTH_CACHE_SECS` (60 s by
   default, 300 s at most), keyed by the token's SHA-256, never the token.
   Refusals and gateway failures are not remembered.
4. The route runs as that zOS user. Database calls go through aura-db,
   whose tenant scoping and row-level security apply (section 2.5 of the
   migration doc).

The id that keys a user's personal org is the zOS **user id**, the
immutable id the desktop app keys its own sign-in and Postgres sync on
(`Owner::Zos { user_id }`, from zOS `/api/users/current`), not the zID
handle (`primary_zid`, like `0://alice`), which is for display. The
gateway's `user_id` is its token's `id` claim (else `sub`), which zOS
sets to that same id. Check it on the first live sign-in: `GET /v1/me`
from a device that already synced to Postgres must return the org the
device created, not 404.

## Configuration

`src/config/` reads every variable once at start; `.env.example` lists
them all by name (a test keeps it complete). Nothing secret is ever
logged or put in an error: secrets are a `Secret` type whose `Debug` is
redacted, and aura-db shows the database URL without its user and
password.

| Variable | Required | Default | What |
|---|---|---|---|
| `PORT` | no | `8080` | Port to listen on, on all interfaces (Render sets it). |
| `AURA_API_LISTEN` | no | | A full `address:port` instead of `PORT`. |
| `AURA_API_REQUEST_TIMEOUT_SECS` | no | `30` | Longest one request may take (1 to 600). |
| `DATABASE_URL` | **yes** | | The Postgres connection string, read by aura-db. Use the app role, not a superuser or `BYPASSRLS` role. |
| `AURA_DB_MAX_CONNECTIONS`, `AURA_DB_MIN_CONNECTIONS` | no | `10`, `0` | Pool size. |
| `AURA_DB_CONNECT_TIMEOUT_SECS`, `AURA_DB_ACQUIRE_TIMEOUT_SECS`, `AURA_DB_IDLE_TIMEOUT_SECS` | no | `10`, `10`, `600` | Pool timeouts. |
| `AURA_DB_STATEMENT_TIMEOUT_MS` | no | `30000` | Longest one statement runs. |
| `AURA_GATEWAY_URL` | no | `https://router.aura.ai` | aura-gateway's origin. HTTPS, or `http` for localhost only. |
| `AURA_GATEWAY_TIMEOUT_SECS` | no | `10` | Longest a call to the gateway takes (1 to 120). |
| `AURA_API_AUTH_CACHE_SECS` | no | `60` | How long an accepted sign-in is trusted without asking the gateway again (0 to 300). |
| `CORS_ORIGINS` | no | none | Comma-separated browser origins allowed to call. Unset sends no CORS headers. |
| `RESEND_API_KEY`, `RESEND_FROM` | no | | Resend, for email. Both or neither. No route sends email yet. |
| `BLOB_READ_WRITE_TOKEN` | no | | The private Vercel Blob store's read-write token, `vercel_blob_rw_<store id>_<secret>` (any other form is refused at start). Without it the uploads routes answer 503. |
| `AURA_API_BLOB_TIMEOUT_SECS` | no | `30` | Longest one call to Blob takes (1 to 300); 504 `BLOB_TIMEOUT` past it. |
| `RUST_LOG` | no | `info` | Log filter. |

## Deploying

It is not deployed yet. To deploy it (Render, like the gateway, is the
conventional choice):

- **Service:** a Render web service on this repo, root directory
  `repos/aura-api`, build `cargo build --release --locked`, start
  `./target/release/aura-api`, health check path `/health`. Its build
  also needs `repos/aura-db` (a path dependency), so the root directory
  must be set inside a checkout of the whole repo, as Render does.
- **Env vars to set:** `DATABASE_URL` (the PlanetScale app role's
  connection string with `sslmode=verify-full`, which only the user has,
  in `~/.aura/.env` today), `BLOB_READ_WRITE_TOKEN` (the **private**
  Blob store's read-write token, from the Vercel project's Storage tab;
  without it uploads answer 503), and optionally `AURA_GATEWAY_URL`,
  `CORS_ORIGINS`, `AURA_API_BLOB_TIMEOUT_SECS`, and `RESEND_API_KEY` with
  `RESEND_FROM`.
- **Before it:** aura-gateway must be deployed with its `GET
  /v1/auth/me` route, or every signed-in request gets
  `AUTH_UNAVAILABLE`. The schema must already be applied
  (`aura db migrate`); aura-api never migrates.
- **The app:** it calls `https://aura-api.onrender.com` (Render's address
  for a service named `aura-api`) unless `AURA_API_URL` says otherwise;
  name the service so, or set `AURA_API_URL` on the desktop.

### Checking uploads live

With a zOS access token in `$TOKEN` (the desktop app's, or `aura login`):

```sh
API=https://aura-api.onrender.com
ID=1764590000000-abc123
printf '\x89PNG\r\n\x1a\nlive-check' > /tmp/check.png
curl -sS -X PUT "$API/v1/uploads/$ID/check.png" -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: image/png' --data-binary @/tmp/check.png        # 201
curl -sS "$API/v1/uploads/$ID/check.png" -H "Authorization: Bearer $TOKEN" | cmp - /tmp/check.png
curl -sS -o /dev/null -w '%{http_code}\n' "$API/v1/uploads/$ID/check.png"   # 401
```

Then in the Vercel dashboard the object is under
`uploads/<owner>/1764590000000-abc123/check.png`; delete it there. A 503
`UPLOADS_UNAVAILABLE` means the token isn't set, 502 `BLOB_ERROR` that
Blob refused it (the log names Vercel's status and code), 503
`AUTH_UNAVAILABLE` that the gateway can't check the token.

## Decisions

Choices made when this was built; each can be changed.

- **Name.** aura-api, not aura-hub, so it is never confused with the
  desktop app's hub.
- **Auth through the gateway.** aura-api holds no Auth0 or zOS secret; it
  asks aura-gateway's `GET /v1/auth/me`, which validates the token the
  same way it does for model calls. The cost is one gateway call per new
  token per cache period. The other working check in the repo is
  z-billing's: it validates ZID JWTs itself against
  `https://zid.zero.tech`'s JWKS. aura-api can switch to that (an
  `Identity` that validates locally) if the extra hop matters; the routes
  don't change.
- **No migrations at start.** The schema is applied with `aura db
  migrate`, so two instances never race to migrate.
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
- **Changed:** the token is checked by aura-gateway instead of zOS
  `/api/users/current` directly; it is a standalone project rather than a
  harness crate on `aura-app`; config is one typed module; the personal
  org is made on first sign-in (`POST /v1/sign-in`) as well as found.
- **Dropped:** the per-account owner hub (a harness session served over
  HTTP, its command journal, projection and placement), the static
  org-to-hub routing file, and the iOS app, `aura-client`, wgpu and
  desktop changes. Those are client and harness work.

## Next

- **Email:** a Resend client on `config::ResendConfig` when a route needs
  to send mail.
