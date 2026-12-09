---
name: Image uploads through aura-api
overview: aura-api gains PUT/GET /v1/uploads/{upload_id}/{name}, signing Vercel Blob with its own BLOB_READ_WRITE_TOKEN; the app uploads and reads its durable attachment copies through it with the signed-in zOS bearer token and holds no Blob token any more.
created_at: 2026-12-09T06:39:06Z
author: 0f31e8364bdb8283b224bf849f37087693a723813ddd358813d6a817423f17f3
model: claude/claude-opus-5-5
machine: aura-rus766-0f31
todos:
- id: api-route
  content: 'aura-api: Blob client, PUT/GET /v1/uploads routes, config, errors, tests with a fake Blob store, README/.env.example/changelog'
  status: pending
- id: config
  content: 'aura-config: AURA_API_URL; drop the held Blob token, keep it never exported'
  status: pending
- id: exec-tools
  content: 'aura-exec-tools: UploadApi client replacing the Blob client and token file, tests'
  status: pending
- id: app
  content: 'aura-app + aura-cli: wire UploadApi with the zOS token, warnings, drop provision-private-blob, tests/it with a fake aura-api'
  status: pending
- id: docs
  content: docs/configuration.md, docs/attachments.md, .env.example, READMEs, changelogs
  status: pending
- id: ship
  content: fmt, clippy, tests for both projects; git_ship
  status: pending
---

# Image uploads through aura-api

aura-api gains PUT/GET /v1/uploads/{upload_id}/{name}, signing Vercel Blob with its own BLOB_READ_WRITE_TOKEN; the app uploads and reads its durable attachment copies through it with the signed-in zOS bearer token and holds no Blob token any more.

## Todos

- [ ] aura-api: Blob client, PUT/GET /v1/uploads routes, config, errors, tests with a fake Blob store, README/.env.example/changelog
- [ ] aura-config: AURA_API_URL; drop the held Blob token, keep it never exported
- [ ] aura-exec-tools: UploadApi client replacing the Blob client and token file, tests
- [ ] aura-app + aura-cli: wire UploadApi with the zOS token, warnings, drop provision-private-blob, tests/it with a fake aura-api
- [ ] docs/configuration.md, docs/attachments.md, .env.example, READMEs, changelogs
- [ ] fmt, clippy, tests for both projects; git_ship

<!-- end of generated header: edit below -->

## Today

The app stages every chat attachment in `<data dir>/uploads` (`aura-exec-tools::uploads::UploadStore`) and, when it finds a Vercel Blob token (`<data dir>/private-blob.token`, or `BLOB_READ_WRITE_TOKEN` held in memory by `aura-config`'s env loader), PUTs it to the private Blob store directly and reads it back from there when the local copy is gone. `aura provision-private-blob` installs the token file.

## The route's contract (aura-api)

- `PUT /v1/uploads/{upload_id}/{name}`, bearer (zOS token, checked through aura-gateway `/v1/auth/me` as every route is). Body is the raw bytes.
  - `upload_id`: 1 to 40 of `[0-9a-f-]`. `name`: 1 to 100 bytes, one plain file name (no `/ \ < > : " | ? *`, no control characters, not starting with `.`, not ending with `.` or a space).
  - `Content-Type` must be `image/png`, `image/jpeg`, `image/gif`, `image/webp` (at most 3.75 MiB, and the bytes must start with that format's signature) or `application/octet-stream` (any other file, at most 10 MiB). Else 415 `UNSUPPORTED_MEDIA_TYPE`; too big 413 `TOO_LARGE`; bad id or name 400 `INVALID_UPLOAD`.
  - 201 `{"upload_id","name","bytes","content_type"}`.
- `GET /v1/uploads/{upload_id}/{name}`, bearer: 200 with the bytes (`application/octet-stream`, `Cache-Control: private, no-store`, `X-Content-Type-Options: nosniff`), 404 `NOT_FOUND`.
- Each user's uploads are kept apart: the Blob pathname is `uploads/<owner>/<upload_id>/<name>`, owner the first 32 hex digits of SHA-256 of the zOS user id, so one user can never name another's.
- 401 `UNAUTHORIZED` without a valid sign-in, 503 `AUTH_UNAVAILABLE` when the gateway can't check, 503 `UPLOADS_UNAVAILABLE` when aura-api has no `BLOB_READ_WRITE_TOKEN`, 502 `BLOB_ERROR` when Blob refuses or answers wrongly (Vercel's error code is logged, never the body), 504 `BLOB_TIMEOUT` past `AURA_API_BLOB_TIMEOUT_SECS` (30 s default, 1 to 300).
- The uploads routes take bodies up to 10 MiB; every other route keeps the 1 MiB limit. Logs carry upload id, size and status, never the token or the bytes.

## The app

- `aura-config`: `AURA_API_URL` (default `https://aura-api.onrender.com`, Render's name for the service). The env loader no longer holds the Blob token; it still never exports `BLOB_READ_WRITE_TOKEN` from an env file and takes it out of the process environment, so agent shells never inherit one left in a `.env`.
- `aura-exec-tools::uploads`: the direct Blob client, the token file and its provisioning go. A new `UploadApi` (aura-api origin plus a `SignIn` that gives the current bearer) is what `UploadStore::with_api` takes. `stage_all` stays local; `copy_to_api` PUTs each staged file; `read` falls back to a GET; `ensure_durable` compares and backfills. Errors say 401 (sign in again), unreachable (names the URL), timeout, or the status and code aura-api gave.
- `aura-app`: the hub keeps one `UploadApi` signed in with the zOS session's access token. Without a zOS sign-in uploads stay on this computer (said once in the log). With one, a failed copy is shown as a chat warning and the message is still sent from the local copy: aura-api isn't deployed yet, and the local copy is what delivers it.
- `aura-cli`: `provision-private-blob` goes; the help snapshot is updated.

## Tests

- aura-api `tests/it/uploads.rs`: a fake Blob store and the stub gateway; round trip, per-user isolation, 401, limits, content types, signature check, no Blob token, Blob down and Blob timeout.
- aura-app `tests/it/uploads_api.rs`: a fake aura-api; round trip through `UploadStore`, read from another data dir, 401, unreachable, no sign-in sends nothing. Unit tests in `aura-exec-tools` and `aura-config` follow the changes.

## Decisions

- Best effort, not blocking: the aura-api copy failing doesn't stop a message; the user sees why. A tampered local copy that differs from aura-api's still fails a forward.
- Uploads stored straight to Blob by earlier builds (`uploads/<upload id>/<name>`, no owner) aren't readable through aura-api; local copies are re-uploaded under the owner when forwarded.
- Default URL `https://aura-api.onrender.com`; change `AURA_API_URL` once the deployment's URL is known.
