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
| `crates/aura-zauth` | The zauth token check below, as a crate of its own with no Aura dependency, so the harness's cloud hub checks its clients' tokens with the same code (`repos/aura-harness/docs/aura-in-the-cloud.md` section 4). |
| `api/aura-api-vercel.rs` | The Vercel Function itself: where Vercel looks for it. |
| `vercel.json` | Every path rewritten to that function; at most 60 s per request. |
| `public/` | The only static files Vercel serves (a `robots.txt`), so the sources are never published. |

## Routes

| Route | Auth | What |
|---|---|---|
| `GET /health` | none | Liveness: the process answers. Use it as the host's health check. |
| `GET /health/ready` | none | Readiness: 200 when the database answers and a sign-in's queries run (a read-only look-up of nobody, so aura-db's schema is there and the role may use it), 5 s each; else 503: `{"status","database","accounts","uploads"}`. `accounts` is `ok` or the step that failed (like `find the user`), never the database's message. `uploads` is `configured` or `not configured` (Blob isn't called) and never changes the status. zauth isn't probed: see How a request is let in. |
| `POST /v1/sign-in` | bearer | The caller's account: `{zos_user_id, user_id, org_id}`. Makes the user and their personal org on first sign-in (D5); safe to repeat. |
| `GET /v1/me` | bearer | The same, read-only; 404 `NOT_FOUND` before the first sign-in. |
| `GET /v1/hub` | bearer | The caller's hub (`{"hub": {...}}`), or 404 (Hubs, below). |
| `POST /v1/hub` | bearer | Register or replace it; 409 `HUB_TAKEN` while another live hub holds it. |
| `POST /v1/hub/heartbeat` | bearer | The hub says it is up: `{"hub_id","wire_version"}`. |
| `DELETE /v1/hub` | bearer | Retire it. |
| `POST /v1/hub/cloud` | bearer, fresh | Make the caller's cloud hub in Aura's boxd account run the build named in the body (the one their members run), refresh or wake it, or carry on; poll until `ready` or `failed` (Cloud hubs, below). |
| `GET /v1/hub/cloud` | bearer | Where making it stands, running no step; 404 when never asked for. |
| `POST /v1/hub/grants/orchestrate` | bearer, fresh | Enable `hub:agent-launch` and `hub:runner-follow` for the current live cloud key. Supply `hub_id` and its public JWK as `public_key`. |
| `POST /v1/hub/cloud/runner` | hub DPoP, `hub:runner-follow` | Probe the current enrolled process, read queue pages and logs, and submit pushed entries. No staging, release, transfer or administrative actions. |
| `POST /v1/hub/cloud/sleep` | bearer, fresh | Hibernate the made hub until the next make. |
| `DELETE /v1/hub/cloud` | bearer, fresh | Destroy it: its machine, keys, grant and `hubs` row. |
| `GET /v1/devices` | bearer | Every published device state: `{"devices":[{"device_id","state"}]}`. |
| `PUT /v1/devices/{device_id}` | bearer | Publish this device's state (a JSON object, at most 512 KiB). |
| `DELETE /v1/devices/{device_id}` | bearer | Forget the device and the commands waiting for it. |
| `GET /v1/devices/{device_id}/commands` | bearer | The commands waiting for it, by id: `{"commands":[{"command_id","command"}]}`. |
| `PUT /v1/devices/{device_id}/commands/{command_id}` | bearer | Leave a command (a JSON object, at most 16 KiB) for a device that has published; the same id again replaces it. At most 64 wait per device. |
| `DELETE /v1/devices/{device_id}/commands/{command_id}` | bearer | Take a command once applied. |
| `PUT /v1/uploads/{upload_id}/{name}` | bearer | Keep the body as the caller's upload in the private Blob store (Uploads, below). |
| `GET /v1/uploads/{upload_id}/{name}` | bearer | One of the caller's uploads, as bytes. |
| `PUT /v1/uploads/{upload_id}/{name}/parts/{part}` | bearer | Store or replace one upload part before completion. |
| `GET /v1/uploads/{upload_id}/{name}/parts/{part}` | bearer | Read one upload part as bytes. |
| `PUT /v1/uploads/{upload_id}/{name}/manifest` | bearer | Complete the upload after all parts are stored. |
| `GET /v1/uploads/{upload_id}/{name}/manifest` | bearer | Read the completed upload’s manifest as JSON. |
| `DELETE /v1/uploads/{upload_id}/{name}` | bearer | Delete one of the caller's uploads. |
| `PUT /v1/media/{media_id}/{name}/parts/{part}` | bearer | Keep one part (at most 4 MiB) of the caller's generated media (Media, below). |
| `PUT /v1/media/{media_id}/{name}` | bearer | Complete it with its manifest. |
| `GET /v1/media/{media_id}/{name}` | bearer | Its manifest, once complete. |
| `GET /v1/media/{media_id}/{name}/parts/{part}` | bearer | One part, as bytes. |
| `DELETE /v1/media/{media_id}/{name}` | bearer | Delete it, manifest and parts. |
| `GET /v1/notes/libraries` | bearer | The caller's synced Notes folders (Notes, below). |
| `POST /v1/notes/libraries` | bearer | The library called `name`, made when there is none. |
| `GET /v1/notes/libraries/{library_id}/changes` | bearer | Files written after a commit number. |
| `POST /v1/notes/libraries/{library_id}/commit` | bearer | A device's changes, all or nothing. |
| `POST /v1/notes/objects/missing` | bearer | Which contents aren't kept yet. |
| `PUT /v1/notes/objects/{sha256}` | bearer | Keep note contents, named by their SHA-256. |
| `GET /v1/notes/objects/{sha256}` | bearer | Note contents the caller keeps, as bytes. |
| `GET /v1/github/app` | none | Aura's GitHub App: `{slug, bot_id, app_id}` (GitHub, below). |
| `POST /v1/github/connect` | bearer | Links to connect the caller's GitHub account: `{install_url, authorize_url, expires_at_ms}`. |
| `GET /v1/github/callback` | browser, signed `state` | Where GitHub sends the browser back: the confirm page. |
| `POST /v1/github/confirm` | browser, signed `pending` form | Keeps the link: the done page. |
| `GET /v1/github/connections` | bearer or hub token (`hub:github`) | The caller's GitHub account and the repositories it reached: `{app, account, repos}`. |
| `DELETE /v1/github/connections` | bearer | Forget the link (204). |
| `POST /v1/github/token` | bearer or hub token (`hub:github`) | `{repo, repository_id?, access}` gives a one-repository installation token, checked live: `{token, expires_at_ms, repository_id, full_name, workflows, statuses}`. |
| `POST /v1/github/protect` | bearer | `{repo, branch}` gives the merge queue's ruleset on the branch: `{ruleset_id, url, created}`, or 409 `GITHUB_MANUAL_STEP`. |

Errors have aura-gateway's shape, `{"error":{"code","message"}}`:
`UNAUTHORIZED` (401), `AUTH_UNAVAILABLE` (503, zauth couldn't be asked
about the token), `NOT_FOUND` (404), `DATABASE_UNAVAILABLE` (503),
`DATABASE_ERROR` (500), the uploads codes below, the device
relay's `INVALID_REQUEST` (400), `TOO_LARGE` (413) and
`TOO_MANY_COMMANDS` (429), the notes codes below, and the GitHub codes below. Every request is bounded by
`AURA_API_REQUEST_TIMEOUT_SECS` (408 past it), and every body but an
upload's or note contents' by 1 MiB. On Vercel, a request body over 4.5 MB is refused by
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
  `application/octet-stream` for any other file. One request carries at
  most 4 MiB (4,194,304 bytes) on Vercel and 10 MiB as a server of its
  own; a larger file goes in parts (below). Any other
  type, or an image that isn't one, is 415 `UNSUPPORTED_MEDIA_TYPE`; over
  the limit is 413 `TOO_LARGE` (a `Content-Length` over it is refused
  before the body is read).
- 201 `{"upload_id","name","bytes","content_type"}`. A single-request
  upload is never overwritten: a second `PUT` of the same id and name is refused by Blob
  (502 `BLOB_ERROR`).

**`GET /v1/uploads/{upload_id}/{name}`**, same header: 200 with the bytes
as `application/octet-stream` (`Cache-Control: private, no-store`,
`X-Content-Type-Options: nosniff`, `Content-Disposition: attachment`), or
404 `NOT_FOUND`.

**Multipart uploads.** To stay below Vercel's 4.5 MB request cap, split the
file into 4 MiB (4,194,304-byte) parts; the last can be shorter. There
is no total upload size cap or per-user upload quota. Use the same bearer
header and `/v1/uploads/{upload_id}/{name}` base path for each request:

1. `PUT .../parts/{part}` with the raw bytes. Number parts from 0, using
   at most nine decimal digits. A 201 JSON receipt contains `part`, `bytes`
   and `sha256` for that part. You can overwrite a part until the manifest
   is written.
2. Wait for **every part PUT to succeed** before sending `PUT .../manifest`.
   The server does not check that all parts arrived. Send a JSON object with
   the whole file's `bytes` (a positive `u64`) and `sha256` (64 lowercase
   hex digits). The 201 JSON response contains `bytes`, `sha256`,
   `part_bytes` (4194304) and `parts` (`ceil(bytes / 4194304)`). Further
   PUTs to either the parts or the manifest return 409 `UPLOAD_COMPLETE`.
3. `GET .../manifest` returns 200 with the manifest JSON. Fetch parts in
   index order with `GET .../parts/{part}`; each returns 200 with the raw
   bytes. Either GET returns 404 if the requested object is absent.

**`DELETE /v1/uploads/{upload_id}/{name}`**, same header: deletes both the
single-request upload and the completed multipart form (manifest and parts)
for the caller's id and name. Returns 204 with no body even if the upload
was absent. The manifest is deleted first and names the parts, so parts
sent without a manifest (an unfinished upload), or left when a delete is
cut short, can't be listed and stay in the store.

**Whose.** Each single-request upload is kept at the Blob pathname
`uploads/<owner>/<upload_id>/<name>`, the owner being the first 32 hex
digits of the SHA-256 of the caller's user id (`zos_user_id`). A file in
parts is kept under the same owner at
`upload-parts/<owner>/<upload_id>/<name>/<part>` and
`upload-parts/<owner>/<upload_id>/<name>/manifest.json`. A caller can
only name their own uploads; another user's are 404.

**Errors of their own:** 503 `UPLOADS_UNAVAILABLE` without
`BLOB_READ_WRITE_TOKEN` (after the sign-in is checked: a caller without
one still gets 401), 502 `BLOB_ERROR` when Blob refuses or answers
wrongly, 504 `BLOB_TIMEOUT` past `AURA_API_BLOB_TIMEOUT_SECS`.

**Blob.** The private protocol of `@vercel/blob` 2.9.0 (API version 13),
as the app used it before: a `PUT` to `https://vercel.com/api/blob/`
with the pathname, private access and no random suffix (single-request
uploads do not allow overwrite),
confirmed by its receipt; a `GET` from
`https://<store id>.private.blob.vercel-storage.com/<pathname>`. Both
send the token as a bearer header marked sensitive, follow no redirect,
and read every body with a bound. Logs carry the upload id, the size and,
for a refusal, Vercel's status and error code: never the token, a body
or the bytes.

## Media

Generated media (video, sound, images and glTF models from the agents'
media tools) is kept per user in the same private Blob store, for any of
the user's devices and cloud agents to play. A clip is usually tens of
MB, and a Vercel Function takes and returns at most 4.5 MB a request
(Blob's own multipart upload wants parts of 5 MB or more), so media goes
through as **parts of 4 MiB** (4,194,304 bytes), each its own Blob object,
plus a **manifest** written last. Same `Authorization: Bearer <zauth
token>` as uploads; `media_id` and `name` follow the uploads' rules.

1. **`PUT .../parts/{part}`**, the raw bytes, `part` from `0` to `63`
   with no leading zero: every part but the last exactly 4 MiB. 201
   `{"part","bytes","sha256"}`. A part may be sent again until the
   media is complete, so a retry after a lost answer is safe; after, 409
   `MEDIA_COMPLETE`.
2. **`PUT /v1/media/{media_id}/{name}`**, JSON `{"bytes","content_type",
   "sha256"}` (the whole file's size, type and lowercase hex SHA-256):
   201 with the manifest, `{"bytes","content_type","sha256",
   "part_bytes","parts"}`, `parts` being `bytes` over 4 MiB rounded up.
   Once stored the media never changes: a second `PUT` is 409
   `MEDIA_COMPLETE`. The type is one of `video/mp4`, `video/webm`,
   `video/quicktime`, `audio/mpeg`, `audio/mp4`, `audio/wav`, `audio/ogg`,
   `audio/flac`, `image/png`, `image/jpeg`, `image/gif`, `image/webp`,
   `model/gltf-binary` (else 415 `UNSUPPORTED_MEDIA_TYPE`); at most 256
   MiB (else 413 `TOO_LARGE`).
3. **`GET /v1/media/{media_id}/{name}`** gives the manifest (404 until
   complete), and **`GET .../parts/{part}`** each part, as
   `application/octet-stream` with the uploads' headers. aura-api can't
   read 256 MiB back inside one request, so it doesn't check the parts
   against the manifest: the reader checks each part's size and the
   whole file's SHA-256.

**`DELETE /v1/media/{media_id}/{name}`** deletes the manifest and every
part: 204, there or not. Keys are
`media/<owner>/<media_id>/<name>/manifest.json` and `.../<part>`, the owner
as for uploads. Errors of their own: 400 `INVALID_MEDIA` (a bad part
number, an empty part, a manifest that isn't one), 409 `MEDIA_COMPLETE`;
a bad id or name is the uploads' 400 `INVALID_UPLOAD`; no
`BLOB_READ_WRITE_TOKEN` is 503 `UPLOADS_UNAVAILABLE`.

## Notes

The desktop app's Notes sync (`repos/aura-harness/docs/notes.md`, Sync)
goes through these routes and nowhere else: a note folder syncs as a
**library** of the signed-in ZID user, the same folder on every
computer. Records are aura-db's notes tables
(`repos/aura-db/crates/aura-db/migrations/0005_notes.sql`); contents are
in the private Blob store the uploads use. Every route needs
`Authorization: Bearer <zauth token>`, makes the caller's account on
first use as `POST /v1/sign-in` does, and answers `Cache-Control:
no-store`.

**The model.** Each file of a library is one row: its `path`, a
`version` bumped by every commit to it, the `sha256` and `size` of its
contents, and `seq`, the library's commit number that last wrote it. A
deletion keeps the row as a tombstone (`deleted`, no `sha256`), so every
device sees it. A device keeps, per path, the version and hash both
sides last agreed on, and per library the highest `seq` it read; each
sync it reads the changes since that number, sends what changed on its
side, and takes what changed on the other.

- **`GET /v1/notes/libraries`**: `{"libraries":[{"library_id","name","created_at_ms"}]}`, by name.
- **`POST /v1/notes/libraries`** `{"name"}`: the library with that name
  (trimmed, 1 to 120 characters, no `/`, `\` or control character),
  200, or a new one, 201: `{"library":{...}}`. Two computers linking the
  same folder name at once get the same library.
- **`GET /v1/notes/libraries/{library_id}/changes?since=&limit=`**: the
  files written after commit `since` (default 0), oldest first, at most
  `limit` (1 to 1000, default 1000):
  `{"entries":[{"path","sha256","size","version","deleted","seq","updated_at_ms"}],"cursor","more"}`;
  `cursor` is the last entry's `seq` (or `since`), and `more` says
  another page follows.
- **`POST /v1/notes/libraries/{library_id}/commit`**
  `{"entries":[{"path","base_version","sha256"}|{"path","base_version","deleted":true}]}`,
  at most 200, each path once: all or nothing, in order. Each entry
  answers in `{"results":[...]}`:
  - `{"status":"ok","version","seq"}`: written. Deleting a path that has
    no row is `ok` with `version` and `seq` 0.
  - `{"status":"conflict","current"}`: `base_version` isn't the path's
    version (0 for a new path); `current` is the row, or `null`.
  - `{"status":"missing_object"}`: the contents aren't kept yet.
- **`POST /v1/notes/objects/missing`** `{"hashes":[...]}` (at most 200):
  `{"missing":[...]}`, those not kept yet.
- **`PUT /v1/notes/objects/{sha256}`**, the raw bytes: kept, 201, or
  kept already, 200: `{"sha256","size"}`. The bytes must hash to the
  name (400 `HASH_MISMATCH`). At most the host's file limit (413
  `TOO_LARGE`: 4 MiB on Vercel, 10 MiB as a server), and 512 MiB of
  contents per user (413 `QUOTA_EXCEEDED`).
- **`GET /v1/notes/objects/{sha256}`**: the bytes, or 404.

Paths are relative, `/`-separated, 1 to 1024 characters, with no empty,
`.` or `..` part, backslash, control character or drive letter; hashes
are 64 lowercase hex digits. Anything else is 400 `INVALID_REQUEST`.
Without `BLOB_READ_WRITE_TOKEN`, contents answer 503 `NOTES_UNAVAILABLE`
(empty contents need no Blob and still work).

**Whose.** The tables' row-level security binds the user as well as the
org, and every query names both, so a member of a shared org never sees
another's notes. Contents are at the Blob pathname
`notes/<owner>/<sha256>`, the owner as for uploads. Another user's
library or contents is 404, as one that doesn't exist.

**Contents no note uses.** A contents row is touched before its bytes go
to Blob and marked stored after. After a commit that wrote something,
aura-api sweeps up to 100 of the caller's contents that no file names
and that weren't touched for an hour: it deletes them from Blob
(`@vercel/blob`'s `del`: a `POST` of their URLs to the Blob API's
`delete`), then their rows. A failed sweep never fails the commit: it is
logged, the contents it was removing are marked not kept (so a device
sends them again rather than naming bytes that may be gone), and the next
sweep tries again.

## Hubs

Where each user's hub is, so every device signed in with the same ZID
finds the same one (`repos/aura-harness/docs/aura-in-the-cloud.md`
section 4). A user has at most one per org: a `local` hub (the desktop
app, named by its `device_id`) or a `cloud` one (a boxd `machine` with
its node `domain`). aura-api keeps where it is and how to check it (its
`wire_version` and its X25519 `public_key`, 64 lowercase hex), never its
keys or tokens.

- **`POST /v1/hub`** takes the registration as JSON: `kind`, `state`
  (`activating`, `active`, `moving` or `retired`), and the fields above
  plus `region`. Its `session_id` is the ZID session of the caller's
  token, never the body's. A cloud hub names its machine and domain, a
  local one its device; names are 1 to 253 of letters, digits and
  `-._:`.
- **Replacing.** A hub may replace itself: the same `session_id`, or for
  a local hub the same `device_id`, keeps its `hub_id`. Any other
  registration replaces it only when it is `activating` or `retired`, or
  its last heartbeat is over 10 minutes old; otherwise 409 `HUB_TAKEN`.
  This keeps a second device from taking over a live hub by accident;
  the database's row-level security is what keeps other users out.
- **`POST /v1/hub/heartbeat`** names the `hub_id` it beats for (400 when
  that hub was replaced) and may update `wire_version`.
- **Storage.** One row of aura-db's `keyed_rows` per user and org (table
  code 52, `hubs`, key = the user's id), so one hub per user per org
  holds by construction.

## Cloud hubs

Every user's cloud hub is made here, in **one central boxd account**,
with aura-api's own `BOXD_API_KEY` (`src/cloud_hubs/`;
`repos/aura-harness/docs/aura-in-the-cloud.md` section 4,
"Activation"). The desktop's coordinator switch and
`aura cloud activate` call `POST /v1/hub/cloud` with the user's own
zauth token and `{}`. The hub runs the release CI published
(`POST /v1/cloud/images`), the one cloud VM launches use; no setting
names a release. A nonempty payload is rejected, including a cached build
from an old client.
The Boxd credential is never sent to any hub, desktop or machine.

- **Polled.** A Vercel Function does no work after it answers, so each
  `POST` runs steps for about 18 s (under the 30 s request limit) and
  keeps where it got to in a `keyed_rows` row per user (table code 56,
  `cloud_hub_makes`). The desktop calls again every few seconds. A
  lease in the row keeps two requests from running steps at once; a
  request cut off mid-step leaves the lease to lapse after 35 s.
- **Steps**, each safe to run again: the machine `aura-hub-<user>`
  (private, isolated, `S2x8`, labelled `aura.role=hub` and
  `aura.user=<user id>`), restored from the published release's boxd
  snapshot, with boxd's restore timer disarmed; wait until it runs and
  check boxd's view of it; a detached setup job (`systemd-run`) checks
  the installed binary against the release's SHA-256. The API embeds the
  same unit and installer as direct activation, so even older snapshots
  wait for a grant before startup. The restored build runs `aura hub
  cloud-setup check` to verify `--cloud`, the `aura-hub` user, no sudo
  and no `local-shell`. It records its machine name and makes its own
  key. The API registers the hub and grants the key. After `aura hub
  granted` persists the grant, systemd enables and starts the service
  and waits for the hub to signal readiness.
- **One hub per user**: one row per user, one machine name per user, and
  a machine of that name not labelled as the user's hub is refused. A
  live cloud hub already in the user's `hubs` row is returned as it is.
- **Wake, no in-place upgrade.** A POST wakes an asleep hub; a failed
  wake leaves it asleep. A made hub keeps the release it was restored
  from: the published binary exists only in its boxd snapshot, so a
  newer release applies when the hub is destroyed and made again, and
  `reason` says so meanwhile.
- **Eligibility.** While CI has published no release, or boxd can't
  restore its snapshot, the answer is 503 `HUB_RELEASE_UNAVAILABLE`
  ("No published cloud release is available yet.") and nothing is made
  or counted. The existing 409 `CLOUD_ORG_SHARED` second-user guard
  still applies.
- **Limits.** At most 3 new attempts per user a day (429
  `TOO_MANY_HUBS`); an attempt is given up after 20 minutes; a transient
  boxd error is retried on the next poll, ten times in a row at most.
- **Clean-up.** An attempt that fails for good (a broken fence, failed
  checks or install, a refusal, the deadline) destroys the machine,
  deletes every key of its name, revokes its grant and retires its row.
  What can't be cleaned up is said in `reason` and retried by the next
  request. `DELETE /v1/hub/cloud` does the same for a made hub.
### Fleet authorization and migration

Every launch, even before activation, with a desktop hub, or during a
replacement, must use production aura-api’s existing `BOXD_API_KEY`. Never
swap it for a desktop key, share machines or export credentials. The
following static setting applies to enrolled fleet roles, not account VM provisioning. Missing or
invalid entries never fall through to another catalog or a desktop key.
No setting names a release: cloud hubs, static-roster runners and cloud VM
launches all use the release CI published through `POST /v1/cloud/images`
(a GitHub OIDC token for the main workflow, the build and its sha256),
checked against its receipt and restorable in boxd. No client can register
a build. The published image adds git (from Ubuntu's archive when boxd's
base lacks it) and GitHub CLI at a pinned, sha256-checked version
(`GH_VERSION`, `GH_SHA256` in `routes/fleet/images.rs`), which static
runners require; an image without either working is never captured.

- `AURA_API_CLOUD_SLOTS` maps ZID subject to a map of approved VM names to
  string labels. `aura.role` must be `build-provider`, `queue-runner`,
  `coordinator` or `agent`. Use globally distinct, permanent slot names;
  never recycle them across tenants or include secrets in labels. The API
  sets `aura.user`, `aura.managed`, `aura.release` and `aura.build`, so the
  roster may set none of them. Enrollment
  authorizes the listed lifecycle actions except that queue-runner slots
  cannot be hibernated or destroyed during the handoff hold. The API adds
  `aura.user` from its account DB and `aura.managed=fleet-v1`.
- `POST /v1/cloud/fleet` requires fresh device authentication and only
  accepts `action` and `name` for lifecycle requests. `list` takes an empty name.
  For a historical agent, use the exact name bound to the caller in the database
  for `get`, `hibernate` or `destroy`. For a privileged fleet role, use
  its exact enrolled name; enrollment determines which actions are allowed.
  Only private isolated 2x8 slots with exact labels are accepted. `ensure` is
  blocked for agents and repeatable for eligible enrolled roles; an unbound VM is never adopted or replaced. No general Boxd
  RPC, command execution, environment, fork or snapshot input is accepted.

### Legacy fleet requests for ordinary agents

Older clients post `action=bootstrap`, `name`, `agent` and `owner` to
`POST /v1/cloud/fleet`. The API validates the canonical installation and
agent name and creates the real `aura-agent-…` machine. Its name, Boxd host
and claimed node ID must agree before the desktop sends its bearer. Native
launches still use `aura-vm-…`. Both routes require the same GitHub write
access and verified main snapshot. This old route places only the account's
primary (ordinal 0); `/v1/cloud/vms` and `/v1/cloud/launches` place any
number of members, each on the next free name. Use the name
from inventory for lifecycle operations. Neither an `agent_grants` row nor a static agent slot
can provision another machine; `ensure` is blocked for agents.

For inventory, send `action=list` with an empty `name` and no `agent` or
`owner`. The response includes the account VM if present, the caller's
historical database agent bindings (even without a current grant), and
runner inventory the caller is authorized to see. A historical binding is
cleanup-only: allowing wake, even for a writer, would wake a machine with no
current reservation.
Only the current reserved image with matching ownership and generation can
wake under an installation name. Retired static agents with server-stamped tenant labels
can be inspected, hibernated or destroyed by their owner, not restarted.
Runner release selection ignores old `agent_grants`
rows, including their release pins.

### Cloud hub orchestration

Cloud activation and selecting a cloud runner with an active hub request
orchestration automatically through the signed-in device. The API checks the
current grant again while writing it. An existing coordinator reservation
scope survives. A bare key registration grants no launch or runner permissions. Each delegated call rechecks the
grant, tenant, hub registration and running private VM. The agent and
queue endpoints retain their separate capacity and repository checks.

See the [orchestration plan and rollout](../../docs/cloud-orchestration.md)
and the [runner hold](../aura-harness/docs/runner-handoff-hold.md).

### Follow verified main builds for new runners

For disposable tests leave `AURA_API_CLOUD_SLOTS` unset. This option
replaces per-build registration, not capacity approval.

1. Start a dedicated, private, isolated Linux `build-provider` running the
   updated Aura publisher with its system jail and the standard provider
   spec for `cypher-asi/aura-harness`. Use the HTTPS GitHub origin with
   `origin/main` history. Place the operator-owned `follow-main-v1` marker
   in `/home/boxd/aura-builds/` before publisher startup. Do not share it
   with on-demand build clients. The API does not provision this first VM.
2. The publisher checks for merged PR commits with successful main push CI
   every four minutes. It builds in the isolated tips lane, checks the
   executable's node protocol, cache attestation and unpacked digests, then
   atomically replaces the private `main-v1.json` in that directory.
   Never log or distribute this file. A failed check leaves it unchanged.
3. With a separate administrative role, create a `fleet_channels` row for
   the org/user, `holder` name and immutable Boxd `instance_id`. Enable it
   for the trial and use its generated `pin` as `release_sha` on **new**
   runner grants below. Never reuse an executable digest as a
   channel ID, convert fixed grants, or mix pins for the same account.
   Missing, disabled or conflicting grants cannot launch machines.
4. Fresh allocations read the receipt from that provider by ID. The API
   records each machine's actual build and digest in `fleet_versions` when
   binding the slot. Existing machines do not need the provider to list or
   renew. A new green build needs no grant change, environment update or
   receipt upload. This does not lift the production runner handoff hold.

### Registering one fixed private fleet build for database grants

For a disposable queue candidate, leave `AURA_API_CLOUD_SLOTS` unset.
Use the API's existing private Blob store.
The binary stays on its private build provider or queue runner. Register
its download receipt once per approved executable, not per user or repo.

1. Obtain the reviewed Linux node executable, its independently approved
   full Git commit and SHA-256, and the publisher's private JSON receipt
   (`build`, `sha256`, `commit`, `holder`, `capability`). Do not use a
   developer build, inspect cache keys or send this receipt to a desktop.
2. Build `cargo build --locked -p aura-api --example stage_fleet_release`
   without credentials. In an authorized isolated server environment with
   the service's Boxd and private Blob integrations, run
   `stage_fleet_release <commit> <sha256> <executable-path>` with the receipt
   on private stdin. Never pass it as an argument or log it. The tool hashes
   the unpacked binary (SHA-256 and BLAKE3 build ID), checks the holder,
   and writes `fleet-releases/v1/<sha256>.json` without overwrite. It does
   not establish provenance, build code, issue grants or start machines.
   After an uncertain result reconcile the existing object before retrying.
3. Independently approve disposable capacity below. The API selects the
   single digest pinned by the tenant's enabled runner grants for the linked
   GitHub ID. No grant, conflicting digests, or a
   mismatched receipt cannot select a build. Disable grants to revoke
   access; do not rely on deleting cached content. Runner receipts and
   grants play no part in `/v1/hub/cloud`, which runs the published release.

### Incumbent runner reconnect (fixtures only)

`POST /v1/cloud/fleet/runner/reconnect` accepts a fresh ZID session and exactly
`name`, `repository`, `repository_id` and `target` as in q1669 (`5c3d46ffc`).
The BLAKE3 name tag is only a lookup check, not proof of ownership. A verified
existing tenant, enrolled isolated running slot and independent authority must
agree. The `queue-incumbent-v1` response is not cacheable. Its opaque bearer
expires at the earlier of 60 seconds and Git lease expiry. A renewal, even
within the epoch, requires fresh evidence.

Under `/v1/cloud/fleet/runner/v1/queue/` only `GET page?finished=N` and
`POST entries`, `act` and `log` are routed. No streaming, preship, arbitrary
remote, lifecycle or handoff. Each call repeats enrollment and tenant lookup,
then checks the exact grant under the authority transaction before dispatch.
The bounded registry stores token digests locally. `Relay::revoke` serializes
with execution; a restart or another replica cannot use a grant. There is no
public revocation endpoint or distributed session service.

**The incumbent relay is disabled in production.** Ordinary fleet inventory has no immutable instance/process
proof. `AppState.runner` stays `None`; no deployment switch enables it. A real
adapter must authenticate the active account/session and enrollment, isolate
one controller, bind the running non-drained process to the immutable VM and
repository/target, and compare its lease against authoritative Git state. It
must fence reads and writes through commit, including deadlines, revocation,
stop and cancellation. A check followed by HTTP to a mutable domain is not
sufficient. Do not enable recovery, start a replacement or change the lease
on refusal. `cargo test -p aura-api --test it cloud_hub::reconnect` uses only
loopback authentication, fake inventory and a locked in-memory journal; it
does not prove real infrastructure or end-to-end runner interoperability.

### Managed queue candidates (separate enrollment; rollout held)

`POST /v1/cloud/fleet/runner/managed` is the explicit desktop switch path,
not a fallback from reconnect. Keep production unenrolled until the evidence
and rollout decision in `repos/aura-harness/docs/runner-handoff-hold.md`.
No client can choose a VM, snapshot, release, command or secret. A deployment
and a working GitHub App alone enable no runner.

**Database-backed runner pool.** Leave `AURA_API_CLOUD_SLOTS` unset.
When the signed-in organization and user have no `runner_grants` rows,
a fresh `prepare` can enroll without manual approval. Membership and a
linked GitHub identity are required. The API checks live landing and status
access for the exact repository name and numeric ID before binding or
writing to the provider. Only the promoted `cloud-images/v2/main.json`
image and its checked immutable receipt qualify, not pending or legacy
images. A missing promotion fails closed. Migration 0014 stores the digest,
capture and repository/target in `automatic_runners` under forced RLS.
Inventory and renewal use that pin even after main advances. Renewal also
checks the sealed receipt, active lease and live GitHub permissions.
An operator can set `enabled=false` on the assignment to revoke it; keep
the row so the same repository and target cannot silently re-enroll.

**Explicit policy.** Any `runner_grants` row for the account takes
precedence over automatic enrollment, even if disabled or for another
GitHub link. Capacity exhaustion does not fall back. To limit the pool, use
one row per allowed machine with a globally fresh eight-hex nonce, existing
org and user IDs, linked GitHub user ID, lower-case GitHub owner login,
target branch, release SHA-256 or channel pin and reviewed clean snapshot (below).
Grants default to disabled. Use a separate trusted administrative role;
never give the runtime role permission to issue grants or bypass RLS.

**Release choice.** To use an existing CI build, approve its executable
SHA-256 and exact first-version capture ID as `release_sha` and `snapshot`.
The pool reads the immutable `cloud-images/v2/builds/<sha>.json` receipt,
not the moving main head. This needs no second private receipt, publisher
VM or download capability. The image must already contain the runner tools.
The API checks restore readiness before and after creation and verifies the
binary. A registered channel still takes precedence (disabled means denied),
then an existing private receipt for a toolchain snapshot (invalid means
denied). Only an absent private receipt permits the CI path. Keep the approved
receipt available across restarts. Static rosters never fall through to grants.

**Enrollment refusal.** `grant_missing` means explicit policy exists but
no enabled row matches the linked GitHub ID. Check the account, link and
operator restrictions. Do not delete policy rows to bypass a denial.
`grant_conflict` means enabled grants disagree on the pin; align them.
`pool_missing` requires server-side pool setup. For `channel_disabled`,
`release_receipt` or `capture_mismatch`, check the channel, storage and
approved pins. Share the request trace with support, never credentials.

For a new repository under that owner, give the GitHub App access and
explicitly choose the cloud runner. `prepare` checks live GitHub permissions
before permanently binding an enabled slot to the repository ID, name and
target. No environment edit or redeploy is needed. Listing shows only bound
machines. A concurrent loser can retry selection; a missing bound machine,
rename, transfer or uncertain allocation requires operator reconciliation.
Never recycle a binding. Under explicit policy, extra capacity or a new owner requires new
approved rows, not a deployment. The pool does not authorize agent launches.

Run `python3 tools/runner-release/rehearse.py` from the repository root
as a non-root user with PostgreSQL tools on PATH. It uses a temporary
socket-only database, fixture services and local Git remotes. It does not
verify a live provider, publish a release or lift the handoff hold.

**Legacy static roster.** If `AURA_API_CLOUD_SLOTS` is set, it takes
precedence for the entire deployment, including on malformed or missing
entries. A new static runner is restored from the release CI published
(503 `HUB_RELEASE_UNAVAILABLE` while there is none) and checks its sha256;
nothing is downloaded and no capability is used. The machine records that
release in `aura.release` and `aura.build`, and its sealed installation
receipt binds it, so a later publish never changes or orphans a bound
runner. The published image must provide the runner's tools (`git`,
`gh`); the start fails closed without them. Static machines made before
these labels must be enrolled again under a new slot. In a disposable
environment, add a **new** permanent slot `aura-queue-<repo8>-<nonce8>`
for the subject. `repo8` is the first eight hex digits of BLAKE3 of `aura-repo:`
followed by lowercase `owner/repo`; `nonce8` is eight fresh lowercase hex
digits. The exact private slot labels include:

- `aura.role`: `queue-runner`
- `aura.queue-v1`: `<repository-id>:<linked-GitHub-user-id>:<target>`.
  Exactly one slot may match. Do not repin or reuse one.
- `aura.snapshot`: optional for static slots, which restore the published
  release instead. For database-pool runners it is the reviewed clean
  toolchain snapshot ID: no running node, saved claim, queue, secrets,
  networks or repository in it. Require systemd, sudo, git, gh, curl, the
  jail prerequisites and warmed dependencies for the repository. Verify
  idle policy separately.

Use an API request deadline within the host limit that accommodates startup
(`AURA_API_REQUEST_TIMEOUT_SECS`, e.g. 55 on a 60-second function).
`prepare` needs a fresh device sign-in, a linked GitHub account with live
push access and an App installation granting statuses write. Only the API
sets the private, GitHub-header-only land secret. It installs the approved
binary by hash and claims a loopback runner. A signed installation receipt
binds the account, link, release, VM ID and process. A clone completes in a
transient unit. If it is still running, retry the explicit switch; never
reclaim a machine after an ambiguous installation or stage.

For a dispatch refusal, correlate `managed runner dispatch failed` with the
existing refusal warning by validated `runner_trace` when supplied. `phase`
is `initial_probe` before installation of the receipt and `pinned` thereafter,
even for probes. `failure` separates Boxd transport, command exit, size and
JSON errors from binding, process, lease and result checks. `vm_exit` is the
command exit code, not an HTTP status. Curl writes the loopback `http_status`
separately to stderr so the response body and failure semantics stay intact.
Only a final numeric marker (100–599) is recorded. Missing fields mean unknown;
these guest diagnostics never authorize a request. Neither stream is logged.
`operation` names the requested API action, so `prepare` and `refresh` remain
distinct even when both send a probe. For curl exit 22 and HTTP 409 only,
`rejection_code` maps exact node replies to `process_changed`, `already_staged`,
`not_staged`, `runner_lease_not_held`, `not_drained_or_release_failed`,
`journal_running`, `pending_not_pushed`, `fresh_clone_required`,
`hub_lease_not_held`, `wrong_clone_or_target` or `wrong_repository`.
All other replies, including missing or changed text, yield `unknown`.

Roll out the API alone. Existing nodes need no restart: curl supporting
`--fail-with-body` preserves the failure body for matching; older curl keeps
`-f` and reports `unknown`. The capability check sends no request. Neither
path retries the operation. Older warnings cannot establish the cause.

`stage` requires a fresh sign-in and copies the drained journal under the
desktop's live lease. The desktop changes owner and epoch in one Git CAS.
Normal calls use device authentication, enrollment and the pinned process;
the node verifies its held Git commit. `drain` and `release-if-drained`
require fresh sign-in for handback. A guest timer can submit its receipt
to `/v1/cloud/fleet/runner/renew` every 20 minutes to rotate only that
slot's GitHub grant while it owns the lease; no credential is returned.
The initial enrollment is bounded to seven days. Hand back before expiry,
upgrading, disconnecting GitHub, rotating the signing key or changing the
catalog. No automatic restart, adoption or replacement is supported.

### Coordinator reservation (fixtures only)

`POST /v1/hub/cloud/coordinator` takes only `{"agent_id":"<64 lowercase hex>"}`. `HubApi::reserve_coordinator` exchanges the owner's grant and signs the request with DPoP. A device bearer, a gateway token and the default hub scopes cannot authorize it. `CloudHubs::live` keeps `coordinator_slots` false; only the disposable fixture issues `hub:coordinator` on make. There is no deployment switch.

Every request, retries included, checks the current grant and key, active cloud registration, ready awake make and running private isolated hub in the owner's tenant. A visible hub with missing or different owner label blocks the operation (`409 CLOUD_ORG_SHARED`). Only aura-api uses boxd. It fixes the size and name, binds one isolated private slot per owner to the hub and agent, refuses mismatched reuse and returns just `{"machine":"..."}`. Retry the same request after a lost response. A receipt is not a running node or permission to move a writer.

Run `cargo test -p aura-api --test it cloud_hub::coordinator` against loopback and in-memory boxd. Before enabling production, require explicit owner enrollment and verify the agent's coordinator assignment server-side, serialize admission with hub lifecycle changes, implement quota, cleanup and authenticated node bootstrap, then prove writer handoff and recovery on disposable infrastructure. The agent ID today binds a new empty slot; it grants no access to agent data.

## GitHub

Aura has **one GitHub App**, the one members' agents push as
(`src/github/`, `src/routes/github/`; the wire is
`aura-hub-client::github`). aura-api holds its private key and its
OAuth client secret; a hub or a device never does. A hub (local, with
the user's ZID; cloud, with its hub token and `hub:github`) asks
aura-api for a one-repository installation token, and aura-api mints it
only for a linked GitHub account that can push to the repository **right
now**.

- **Connecting.** `POST /v1/github/connect` gives the App's install page
  and its authorize page, both carrying a `state` HMAC-signed with the
  client secret (the user, the tenant, 15 minutes). GitHub sends the
  browser to `GET /v1/github/callback`: aura-api checks the state,
  exchanges the `code` for a user token, reads `/user`, the App's
  installations the user sees (an `installation_id` GitHub sent must be
  one of them, else 403) and their repositories, and shows a confirm
  page: "Connect GitHub @login to Aura account …?". Its Connect button
  posts a signed `pending` (10 minutes, at most 200 repositories) to
  `POST /v1/github/confirm`, and only then is the link kept. The confirm
  step stops a link-CSRF. An install waiting for an owner's approval
  says so. The pages load nothing, can't be framed and post only here
  (`Content-Security-Policy: default-src 'none'; style-src
  'unsafe-inline'; form-action 'self'`, `X-Frame-Options: DENY`,
  `Cache-Control: no-store`).
- **What is kept.** One `keyed_rows` row per user (table code 57,
  `github_links`, key = the user's id): the GitHub user id and login,
  when linked, and the repositories reached then (for display). The user
  token isn't kept.
- **Tokens.** `member` is contents and pull requests write; `land` (the
  merge queue runner's) adds workflows and commit statuses write, each
  dropped when the installation wasn't granted it (GitHub's 422, then one
  retry; the answer says which were kept); `read` is contents read. With
  the minted token, aura-api reads the linked login's permission on the
  repository: the user id must be the linked one and the role admin,
  maintain or write (any for `read`), else the token is revoked and the
  answer is 403 `GITHUB_NO_ACCESS`. Logs name the repository, the kind
  and the kept permissions, never a token.
- **Protecting a branch.** `POST /v1/github/protect` needs the linked
  user to be the repository's admin (checked live, with a contents-read
  token then revoked) and the installation to grant Administration and
  Commit statuses write. Then a one-off Administration token creates or
  updates the ruleset "Aura merge queue": require the status
  `aura/merge-queue` from this App (`integration_id`), block force
  pushes, restrict deletions, nobody on the bypass list; the token is
  revoked after. Without those permissions it answers 409
  `GITHUB_MANUAL_STEP`, whose message is the one step and whose `url`
  is the repository's rules settings.
- **Errors**, `{"error":{"code","message",...}}`: 503
  `GITHUB_UNAVAILABLE` (no App configured), 404 `GITHUB_NOT_CONNECTED`,
  404 `GITHUB_NOT_INSTALLED` (with `install_url`), 403
  `GITHUB_NO_ACCESS`, 409 `GITHUB_MANUAL_STEP` (with `url`), 502
  `GITHUB_ERROR` (GitHub's own message only), 400 `INVALID_GITHUB_ASK`;
  a hub token without `hub:github` is 403 `INSUFFICIENT_SCOPE`. Calls to
  GitHub take at most 20 s (10 s to connect).

**The App's settings on GitHub:**

1. Callback URL `<AURA_API_ORIGIN>/v1/github/callback`
   (`https://api.aura.ai/v1/github/callback`), and **Request user
   authorization (OAuth) during installation** on. Generate a client
   secret.
2. Permissions: Contents read and write, Pull requests read and write,
   Workflows read and write, Commit statuses read and write,
   Administration read and write, Metadata read.
3. Set `AURA_API_GITHUB_APP_ID`, `AURA_API_GITHUB_APP_PRIVATE_KEY` (the
   PEM text; one line with `\n` escapes works),
   `AURA_API_GITHUB_CLIENT_ID` and `AURA_API_GITHUB_CLIENT_SECRET`, all
   four or none. Paste the entire PEM, including the `BEGIN` and `END`
   lines, without surrounding quotes. The SHA-256 fingerprint shown by
   GitHub is not the key. A malformed PEM prevents the API from starting.
4. After changing the production variables, redeploy `aura-api`. Check
   `/health` and `/health/ready`, then verify that `/v1/github/app` returns
   the expected App ID and slug. Finish `/github connect` in Aura and
   confirm the repository appears in `/github status`. The public App
   endpoint alone does not verify the OAuth callback or repository access.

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
(`https://zauth.zero.tech`), and aura-api checks it itself, with the
`aura-zauth` crate. It holds no secret for it and calls no gateway.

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
| `DATABASE_URL_UNPOOLED` | no | `DATABASE_URL`, without Neon's `-pooler` | The same database over a direct connection, which aura-db's migrations run on (aura-api applies them itself). Neon's integration sets it. |
| `AURA_DB_MAX_CONNECTIONS`, `AURA_DB_MIN_CONNECTIONS` | no | `10`, `0` | Pool size, per running instance. |
| `AURA_DB_CONNECT_TIMEOUT_SECS`, `AURA_DB_ACQUIRE_TIMEOUT_SECS`, `AURA_DB_IDLE_TIMEOUT_SECS` | no | `10`, `10`, `600` | Pool timeouts. |
| `AURA_DB_STATEMENT_TIMEOUT_MS` | no | `30000` | Longest one statement runs. |
| `ZAUTH_URL` | no | `https://zauth.zero.tech` | zauth's origin: its keys and introspection. HTTPS, or `http` for localhost only. |
| `ZAUTH_ISSUER` | no | `https://zauth.zero.tech` | The `iss` a token must carry: zauth's `JWT_ISSUER`, as its live tokens show. |
| `ZAUTH_AUDIENCE` | no | `zero-vault` | An audience a token must name: zauth's `JWT_AUDIENCE`, as its live tokens show. |
| `ZAUTH_TIMEOUT_SECS` | no | `10` | Longest a call to zauth takes (1 to 120). |
| `ZAUTH_JWKS_CACHE_SECS` | no | `600` | How long zauth's keys are kept before they are fetched again (60 to 3600). |
| `AURA_API_AUTH_CACHE_SECS` | no | `60` | How long an accepted token is trusted without introspecting again (0 to 300). |
| `CORS_ORIGINS` | no | none | Comma-separated browser origins allowed to call. Unset sends no CORS headers. |
| `RESEND_API_KEY`, `RESEND_FROM` | no | | Resend, for email. Both or neither. No route sends email yet. |
| `BLOB_READ_WRITE_TOKEN` | no | | The private Vercel Blob store's read-write token, `vercel_blob_rw_<store id>_<secret>` (any other form is refused at start). Without it the uploads routes answer 503. |
| `AURA_API_BLOB_TIMEOUT_SECS` | no | `30` | Longest one call to Blob takes (1 to 300); 504 `BLOB_TIMEOUT` past it. |
| `BOXD_API_KEY` | no | | The central boxd account's key (`bxd_...`), a `member` key of an org admin: every user's cloud hub is made with it. Without it `/v1/hub/cloud` answers 503 `CLOUD_HUBS_UNAVAILABLE`. |
| `BOXD_ORG` | no | the key's own org | The org hubs are made in. |
| `BOXD_BASE_URL` | no | `https://boxd.sh:9443` | boxd's gRPC endpoint. |
| `AURA_API_GITHUB_APP_ID` | no | | Aura's GitHub App's numeric id (GitHub, above). All four `AURA_API_GITHUB_*` or none; without them the `/v1/github/*` routes answer 503 `GITHUB_UNAVAILABLE`. |
| `AURA_API_GITHUB_APP_PRIVATE_KEY` | no | | The App's private key, the PEM text itself (PKCS#1 as GitHub gives it, or PKCS#8); literal `\n` escapes read as newlines. |
| `AURA_API_GITHUB_CLIENT_ID` | no | | The App's OAuth client id. |
| `AURA_API_GITHUB_CLIENT_SECRET` | no | | The App's OAuth client secret; it also keys the connect flow's signed state. |
| `RUST_LOG` | no | `info` | Log filter. |

## Deploying on Vercel

aura-api runs as one Vercel Function on Vercel's Rust runtime (beta, on
Fluid compute). `vercel.json` rewrites every path to
`api/aura-api-vercel.rs`, which serves every route in Routes (`/health`,
`/health/ready`, `/v1/sign-in`, `/v1/me`, the device relay's
`/v1/devices...`, the uploads routes and the notes routes) with the same router as the
server. Vercel builds it
from source with `cargo build --release --bin aura-api-vercel`, using
the toolchain the repo's `rust-toolchain.toml` pins.

### Set up the 'aura prod' project

1. **Settings, Build and Deployment:**
   - Root Directory: `repos/aura-api`.
   - "Include files outside the root directory in the Build Step": on.
     The build needs `repos/aura-db`, the shared service files under
     `repos/aura-harness/crates/engine/aura-engine-cloud/src/vm/` and
     the top-level `rust-toolchain.toml`.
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
   answers and holds aura-db's schema, which aura-api applies itself on
   an instance's first database request. `"accounts": "migrate"` with
   `"database": "ok"` means the schema couldn't be applied (the log
   says why: often a role that may not create tables);
   `"accounts": "find the user"` (or another step), that the role can't
   use it. Then check sign-in and uploads (below).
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
| `DATABASE_URL_UNPOOLED` | **Yes**, for migrations only, when set. Without it, `DATABASE_URL` with `-pooler` taken out of its host. |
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
- **The schema:** `/v1/sign-in`, `/v1/me` and the notes routes read and
  write aura-db's tables in that database (the notes routes those of
  `0005_notes.sql`). aura-api applies aura-db's migrations itself:
  the server before it serves, a Vercel Function on each instance's
  first database request (a few round trips once they are all applied).
  They run over one direct connection, never Neon's pooler: sqlx holds
  a session advisory lock while it migrates, which a transaction-mode
  PgBouncer can't keep, so two instances never apply one migration at
  once. The role needs to create tables in its database, as Neon's
  `neondb_owner` may.

### Limits on Vercel

- **Files:** a single file request is capped at 4 MiB on Vercel (10 MiB
  standalone). Larger files are stored in 4 MiB parts so each request
  stays below Vercel's 4.5 MB cap (see [Uploads](#uploads)).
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
curl -sS -o /dev/null -w '%{http_code}\n' -X DELETE "$API/v1/uploads/$ID/check.png" \
  -H "Authorization: Bearer $TOKEN"                                  # 204
curl -sS -o /dev/null -w '%{http_code}\n' "$API/v1/uploads/$ID/check.png" \
  -H "Authorization: Bearer $TOKEN"                                  # 404
```

The object was at `uploads/<owner>/1764590000000-abc123/check.png` in the
Blob store (Vercel dashboard, Storage). A 503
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
  zauth. zpay's check doesn't fit: it expects RS256 tokens with
  zpay's own audience from `zid.zero.tech`, and zauth signs EdDSA for
  `zero-vault`. aura-gateway's `GET /v1/auth/me` (the previous check)
  is gone. The JWT is checked with `ed25519-dalek` and `base64`, not
  `jsonwebtoken`, whose pure-Rust backend pulls in `rsa`
  (RUSTSEC-2023-0071) and whose other one needs aws-lc's C build.
- **Readiness is the database.** zauth isn't probed: the keys are
  cached, and a zauth outage already answers 503 per request.
- **aura-api applies the schema.** The deploy has no migration step of
  its own, and a database without aura-db's tables failed every
  sign-in with 500 `DATABASE_ERROR`. aura-api runs aura-db's migrations
  once per process (`src/schema.rs`), over a direct connection so
  sqlx's advisory lock serializes instances; on Vercel lazily, so
  `/health` and uploads never wait on the database. There is no switch
  to turn it off: add one if a role without DDL rights is ever used.
- **Vercel, on its Rust runtime.** One function serves every route
  through the same axum router the server uses, so nothing is ported to
  another language. The runtime is in beta on Vercel; the server binary
  stays, so leaving Vercel is a build command, not a rewrite.
- **4 MiB parts on Vercel.** Vercel Functions take and return at most
  4.5 MB per request. Keeping larger files in parts lets the desktop app
  store and retrieve them without sending the whole file in one request.
  The 4 MiB file limit on Vercel (10 MiB standalone) applies only to a
  single-request upload; the 3.75 MiB image limit on that route is unchanged.
- **No file size limit, no quota.** Decided by the user on 2026-12-20
  ("remove limit of 10 mb for file uploads should be no limit"): a file in
  parts has no cap on its total size or its number of parts, and no
  per-user quota is added. Don't add a total cap back; the only sizes
  checked are of one request body.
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
- **Uploads per user, by path.** `PUT`/`GET`/`DELETE /v1/uploads/{upload_id}/{name}`
  keeps the app's own ids and names, so its `AttachmentRef`s need no
  mapping; the owner hash in the Blob key keeps users apart without a
  database row per upload. Stored objects are always
  `application/octet-stream` in a private store and served as an
  attachment, so no upload is ever rendered by a browser.
- **One crate.** Config, auth, database and routes are modules of
  `crates/aura-api`; it splits into crates when a second binary needs a
  part.
- **Notes sync is aura-api's only.** The desktop's Notes sync used
  textcat's cloud with the zOS token; it now goes only through the notes
  routes with the ZID token, and textcat's cloud client is gone. Notes
  kept in textcat's cloud are not moved over: a folder that synced there
  syncs here from its files on the computer.
- **The sync model is the one the desktop already had.** Notes are plain
  files in folders, edited on several computers, sometimes offline.
  Each path has a version, and a commit names the version it builds on,
  so a write never lands over one it didn't see (optimistic
  concurrency); there is no lock or lease to lose. The server decides
  nothing beyond "is your base current": the device merges.
- **Conflicts keep both.** A stale commit answers `conflict`; the
  desktop then keeps its own file at the path, writes the other version
  beside it as `<name> (conflict <device> <time>)`, and commits its own
  over the version it now has. An edit beats a delete, and a deletion
  stays as a tombstone so every device sees it, moving the file to the
  Notes trash rather than deleting it.
- **Libraries by folder name.** A folder named "Notes" on two computers
  is one library, found or made by `POST /v1/notes/libraries`, as the
  desktop linked folders before.
- **One commit number per library.** A library's commits take its row
  lock, so commit numbers become visible in order and a device that
  reads "after N" never skips a write that landed late.
- **Contents by hash, in Blob.** The same contents are kept once per
  user, a retried upload is harmless (a note's object may be
  overwritten; an upload still may not), and the database holds no
  note text. Unused contents go after an hour, so a device that sent
  bytes and hasn't committed yet keeps them.
- **512 MiB per user, 4 MiB per file on Vercel.** The quota is what
  textcat's cloud gave each user. The file limit is Vercel's request
  body cap (Limits on Vercel); a larger note stays on its computer, and
  the desktop says so, while the rest of its folder syncs.
- **Notes are the user's, not their org's.** Notes are personal: the
  policies bind the user as well as the org, so sharing an org later
  shares nothing of them.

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

## Operator check: private build holder

Do not test visibility by making a hub: success can change infrastructure.
`check_holder` is a standalone operator executable, not a deployed HTTP route.
It uses the API's Boxd configuration parser, `GetVm` client and private holder
policy. It cannot retrieve secrets from Vercel. Access is controlled by the
production execution environment, not by an Aura user token.

Build from `repos/aura-api` without secrets using `cargo build --locked -p aura-api
--example check_holder`. In an authorized, private job with the active aura-api
Production `BOXD_API_KEY` and matching `BOXD_BASE_URL` override if configured,
run `target/debug/examples/check_holder` with the current build's holder name
as one line on private stdin. Do not copy credentials, enable tracing, echo
input or use a desktop key. If production injection isn't authorized, stop.

Report only the verdict. `visible-eligible` (exit 0) confirms visibility and
private holder role, not build availability. `visible-ineligible` confirms
visibility but fails policy. `permission-denied` means GetVm was refused;
`absent-or-hidden` cannot distinguish absence from concealment. Other failures
(including `missing-key`) are inconclusive. A local run is not production proof.

### What GitHub deployment status proves

A successful Vercel status on `main` does **not** run `check_holder`.
The GitHub workflow tests with offline settings; Vercel builds the
`aura-api-vercel` binary, not Cargo examples. Neither deployment success
nor readiness says anything about `GetVm`. Do not add a build-time check:
it would couple unrelated releases to Boxd and has no trusted current target.

The desktop supplies the current holder in the build request. Admission can
fail before that holder is recorded, so the last stored make or a machine
found by listing is not a substitute. To verify, an authorized operator needs
both the current target from that desktop and private production execution
as described above. Return only the fixed verdict over a private channel.
Repository access alone is not authorization to query machines.

### Decision: refuse unfenced runner reads

A page requires an independently registered, authenticated channel to the exact
running start and one exclusion interval from admission through result validation.
Every lifecycle, drain, session, enrollment, peer and canonical Git lease writer
(including same-epoch renewal) must participate. A transition retires earlier
grants even if every visible value is restored. Reject missing or ambiguous
proof, lost exclusion, timeout or expiry. Never retry against a replacement.

`runner::page::local` and the harness `runner::local` model this with disposable
in-process endpoints in separate workspaces. Allocation identity authenticates
only that local endpoint. Neither a stable owner, a PID, an HTTP bearer nor Git
observations bracketing a request establish continuity. There is no remote
start attestation or shared writer fence here; keep production disabled until
both exist, including cancellation-safe deadline enforcement at the peer.

### Ordinary managed VMs: verified main images

`POST /v1/cloud/images` accepts only a GitHub Actions OIDC token for the
canonical main push workflow, run, attempt, commit and binary checksums.
The unprivileged build job hands its executable to an isolated publication
job. A short-lived public prerelease transports the compressed binary, not a
credential. Aura API checks the uncompressed SHA-256 on a clean private
machine **before** installing it. No user workspace, node state, GitHub
credential, runner secret or publisher disk is captured. A 10-minute Boxd
timer covers interrupted staging. The job polls with the same identity until
version 1 is ready. Private Blob `cloud-images/v2/builds/{sha256}.json` binds
commit and executable build ID to the exact capture ID, name and version.
Only serialized CI promotes `main.json`; a stale run cannot rewind it.

For resumable workspace seeds, deploy this API first. Until v2 promotion it
reads the v1 head with its own receipts. Publish a fresh v2 managed image
with the updated node before upgrading placement hubs. The image links
`/workspace` to `/var/lib/aura-workspaces/current` so a verified sibling
checkout can replace the empty directory atomically. Do not reuse v1 captures.
Old hubs can still POST once with Content-Length but retain their client
deadline. New hubs require authenticated GET status on `/v1/workspace/seed`
and reject older nodes without it. Roll hubs back first if necessary.

Only flushed bytes advance the resume offset. Retries use the same claim,
commit, branch, size and BLAKE3 digest. The 60-second idle and 30-minute
overall limits include retries and checkout. Resume and completion receipts
last only for the live node session. After a restart use a fresh placement;
the next writer cleans abandoned managed stages under an exclusive lock.

Rerun the main workflow after a failed capture. Never refresh a published
snapshot in place. A missing, archived or superseded image fails closed.

Boxd `shared=false` is the protobuf default (absent on the wire). Both
the creation receipt and a fresh lookup by immutable ID must be consistent
with private use. Either `org` or `org_id` signals sharing; billing fields
do not. After a rejected staging check, a unique key-prefix metadata match
can suggest the configured key kind, never authorize it. Unknown or unavailable
metadata is not evidence of a credential problem.

`POST /v1/cloud/vms` and `/v1/cloud/launches` use fresh Aura authentication, not the runner fleet
roster. Start and wake need either a cloud VM grant (any `vm_slot_grants`
row, which only an operator writes; the application role can only read it)
or, for this repository's shared compute, the account's linked GitHub
identity retaining write access to the pinned project. A grant is spend
authority only: it never sets how many machines an account has. No
environment setting authorizes an account. A signed-in account alone is
not enough: that would let any new sign-up start a paid VM.
The API checks write access with a short-lived server-only probe.

**No fixed number of slots.** A user has as many cloud VMs as they launch,
one per member. Before provider creation, the API commits a unique
`account_vms` reservation for the first free machine name: `aura-vm-<user>`,
then `-1`, `-2` and so on (ordinals are bounded only by their `smallint`
column, migration 0013). A name is free when it has no reservation and boxd
has no machine of it, so a name a destroyed machine left is used again before
a new one. A boxd machine without a reservation keeps its name and is
skipped, never adopted; one start passes at most four such names, then
answers `CAPACITY_EXHAUSTED` asking support to remove them. boxd's own account quota, if reached, refuses the
create (`PROVIDER_REFUSED`, `RESOURCE_EXHAUSTED`); the API sets no count of
its own. List, stop and deletion stay available to the owner after access
revocation. The client selects the verified main receipt, then passes its
SHA-256 back at bootstrap. The API rejects selection drift, restores by ID,
checks the snapshot again, and checks the executable on that very instance
before starting and claiming the node. The client verifies the claim's build
and machine labels before it sends project history. No start request can
supply a snapshot, executable URL, script or secret. A failed claim triggers
instance-specific cleanup. After a lost response inspect the account's
machines; do not adopt or automatically delete a preexisting machine. An
ambiguous create or failed cleanup keeps the reservation. After draining
in-flight requests, an operator must verify the provider operation has
finished and that the exact instance is absent before clearing only the
matching tenant and generation. A confirmed destroy releases that generation
automatically. Runner workflows and legacy enrolled machines remain separate.

**Fresh placement is not recovery.** A member with a reservation, even a
stopped or never-enrolled one, gets no second machine: it is told to wake
it. A different member takes the next free name beside it. For a legacy
primary without a member binding or recovery receipt, two read-only provider
lookups must agree on instance and labels, including valid member and
install identity. The API checks tenant, owner, isolation and generation and
rechecks the reservation. This evidence only excludes the incumbent: it
cannot enroll, adopt, wake or recover it. A conflicting receipt, ambiguous
identity, provider error or duplicate member blocks placement, since a second
machine for the incumbent's member must not be made. Bootstrap repeats
selection, rejects a stale name (another start took it: `VM_SLOT_OCCUPIED`;
select again) and reserves the member and name atomically before creation.
A launch just started is dated at reserve, so another member's start does
not sweep it until it has been idle for ten minutes.

**Cancelling a managed start before its first turn.** Cancellation targets only
an allocation claimed by that start. It does not guarantee capacity is free.
Without a fresh claim, the harness does not look up, adopt, wake or recall a
namesake to clean it up. With a claim, it sends `action: cancel` to
`POST /v1/cloud/vms` with the claimed name and `aura.generation` label as
`generation`. Before any provider lookup, the API requires the account name
and a SHA-256 generation matching the current reservation. It checks the VM
labels on both lookups, destroys by immutable instance ID and releases only
the matching tenant and generation after the provider confirms deletion.
A missing VM is a refusal, not proof of cleanup. The harness keeps an existing
placement fenced until the API acknowledges cancellation.

**Upgrade and recovery.** Deploy the API with `cancel` support first, then
upgrade the harness. The guarantee requires both: an older harness can still
request name-only `destroy`, and a newer harness cannot safely fall back to
that action if an older API refuses `cancel`. If the claim or acknowledgement
is lost, do not retry by name. Drain in-flight work and check the reservation
and provider operation. Clear only the original tenant and generation, and
only after proving the operation is finished and the exact instance is absent.
If a successor holds the slot, leave it alone; if ownership or absence is
uncertain, leave capacity reserved and escalate.

**Diagnosing VM refusals.** Search server logs for `cloud_vm` and `action`.
Pair INFO `started` and INFO `success` or WARN `refused` by `request_id`.
This random ID covers one HTTP request only, not a user or a select/bootstrap
pair. It is omitted if randomness fails. Authentication extraction and
malformed JSON can fail before these events. Interpret `stage` as follows:

- For `action=model`, `stage=model_plan` alone cannot identify the failed
  call. Use the server-only `operation` field on newer refusals. `revision`,
  `attachment`, `grant_labels`, `gateway_sign` and `legacy_*` cover local
  checks and preparation. `stage_secret`, `switch_plan` and `remove_old`
  distinguish inert staging, conditional Boxd attachment and withdrawal.
  `node_probe` is the check before any of those that the machine's node CLI
  lists `--model-only` (`aura node claim -h`): under `model_plan` the probe
  itself could not run or exited non-zero. `node_exec` means the update's Exec
  failed; `node_exit` means the update ran and exited non-zero, with its
  status in `exit_code` (2 is the CLI refusing its arguments, 1 the node or
  its listener refusing the update); `node_ack` means the revision reply was
  unacceptable. `grant_access`, `activate` and `confirm`
  cover credential validation, secret activation and final VM verification.
  Cleanup preserves the primary failure; this is not proof of rollback.
  From `switch_plan` onward the revision may have advanced. Check inventory
  before any explicit retry; never automatically replay a paid turn.
  Boot success does not verify API `select` support, Boxd expected-spec
  updates or `--model-only` support in the running listener.
- For `action=model`, `stage=model_node` means the machine's node build is
  older than model-only claims: its CLI help does not list the flag. Nothing
  was changed on the machine, so its launch plan, labels and claim are as
  they were. A launch pins its node, so the member needs a new machine made
  from a current image; check that `cloud-publish` has registered one since
  the switch (`POST /v1/cloud/images` answered 200).
- `account_lookup` precedes selection. Successful `select` proves neither
  writer access nor capacity. `github_link_missing` means no link;
  `github_link_lookup`, `github_configuration` and `writer_lookup` indicate
  check failures. `writer_denied` means the pinned project and role check
  returned false, including insufficient write access.
- `image_selection` means no usable verified receipt. `digest_mismatch`
  means the submitted pin differs, possibly after promotion. `owner_mismatch`
  and `name_mismatch` concern identity; `slot_validation` checks agent and
  installation format.
- `namesake_exists` and `reservation` concern existing machines or capacity.
  From `restore` through `retain`, creation may have happened. After local
  `claim`, `proxy_port` pins the default proxy to the node on port 8080 and
  `proxy_challenge` turns off the browser challenge for that instance only.
  The node still requires its bearer token. Either failure triggers rollback.
  Follow the reconciliation procedure above before retrying, especially on
  an uncertain cleanup outcome. `current_instance` and
  `lifecycle_operation` concern an existing VM lookup or operation.

Keep stages server-side. Do not collect credentials or request bodies for correlation.

Terminal events include `duration_ms` (monotonic handler time including
rollback) and `cleanup` (bootstrap rollback only). `running_timeout` means
readiness polling exhausted its budget; `running` or `running_recheck` means
a lookup or binding check failed. The stage stays at the original failure
even if cleanup fails.

- `none`: no rollback attempted. This is also normal on success.
- `destroy_confirmed`: the provider confirmed deletion by instance ID and
  the generation-guarded release returned successfully. A replacement
  generation is not released.
- `create_uncertain`: no trusted creation receipt. `destroy_uncertain`:
  deletion was not confirmed. Both leave the reservation in place.
- `release_uncertain`: deletion succeeded but the database release may or
  may not have committed. The response and `stage` still identify the launch
  failure. Read the reservation before intervening. If it is absent or a
  successor generation holds it, take no release action.
- `generation_missing`: deletion succeeded but no generation was available
  for a safe release.

For uncertain outcomes or a missing terminal event, do not blindly retry,
adopt a namesake or delete by name. Drain in-flight work, reconcile provider
operations and ownership, and verify exact instance absence before clearing
only the original tenant and generation. If ownership or absence cannot be
proved, leave capacity reserved and escalate.
