---
name: Image uploads through the hub's Blob token
overview: 'Move Vercel Blob access off the desktop app: aura-gateway (the deployed server the app already signs in to) gets authenticated attachment PUT/GET endpoints that proxy to the private Blob store with its own BLOB_READ_WRITE_TOKEN, and the app''s upload store talks to those endpoints instead of reading the token.'
created_at: 2026-12-09T03:57:20Z
author: dd96b7d878ff5b138bded0c89bd76630372b0a69d23640c510ce230d94d4887a
model: claude/claude-opus-5-5
machine: aura-rus757-dd96
todos:
- id: gateway
  content: 'aura-gateway: Blob client + /v1/attachments PUT/GET with auth, limits, tests, docs, changelog'
  status: pending
- id: tools
  content: 'aura-exec-tools: replace blob/provision with HubUploads client; stage reports local-only reason; tests with mock gateway'
  status: pending
- id: config
  content: 'aura-config: drop blob_token reading, keep the name held and scrubbed'
  status: pending
- id: app
  content: 'aura-app + aura-cli: install HubUploads, show errors, drop provision command; tests'
  status: pending
- id: docs
  content: docs/attachments.md, .env.example, changelog entries
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests, hakari, file-size check in both workspaces; ship
  status: pending
---

# Image uploads through the hub's Blob token

Move Vercel Blob access off the desktop app: aura-gateway (the deployed server the app already signs in to) gets authenticated attachment PUT/GET endpoints that proxy to the private Blob store with its own BLOB_READ_WRITE_TOKEN, and the app's upload store talks to those endpoints instead of reading the token.

## Todos

- [ ] aura-gateway: Blob client + /v1/attachments PUT/GET with auth, limits, tests, docs, changelog
- [ ] aura-exec-tools: replace blob/provision with HubUploads client; stage reports local-only reason; tests with mock gateway
- [ ] aura-config: drop blob_token reading, keep the name held and scrubbed
- [ ] aura-app + aura-cli: install HubUploads, show errors, drop provision command; tests
- [ ] docs/attachments.md, .env.example, changelog entries
- [ ] fmt, clippy -D warnings, tests, hakari, file-size check in both workspaces; ship

<!-- end of generated header: edit below -->

## Where the hub's token lives

In this repo the only deployed server the desktop app authenticates to is aura-gateway (`repos/aura-gateway`, Render, `AURA_GATEWAY_URL`, default `https://aura-router.onrender.com`), with the user's zOS JWT. Its config is environment only, so `BLOB_READ_WRITE_TOKEN` goes in the gateway's environment. The "hub" inside aura-app is the user's own process, so it is the client here.

## Design: the gateway proxies (not client tokens)

The store is private. Vercel client upload tokens only cover PUT; reading a private object back needs the read-write token, so the server has to proxy reads anyway. Proxying both ways keeps one path, lets the gateway check size and type on the actual bytes, and keeps the long-lived token on the server. Objects are at most 10 MiB, so buffering is fine.

HTTP contract (JSON errors as the gateway's `{"error":{"code","message"}}`):

- `PUT /v1/attachments/{upload_id}/{name}?kind=image|file`, `Authorization: Bearer <zOS JWT>`, `Content-Type: <media type>`, body = the bytes. `201 {"pathname", "bytes"}`.
- `GET /v1/attachments/{upload_id}/{name}`, same auth. `200` bytes (`application/octet-stream`), or `404 NOT_FOUND`.
- Errors: `401 UNAUTHORIZED`, `503 BLOB_NOT_CONFIGURED` (no token on the gateway), `413 PAYLOAD_TOO_LARGE`, `415 UNSUPPORTED_MEDIA_TYPE`, `400 BAD_REQUEST` (bad id or name, empty body), `409 ALREADY_EXISTS`, `429 RATE_LIMITED`, `502 STORAGE_ERROR` (Blob refused; Vercel's code only, never the body).
- Limits: image 3.75 MiB, media type one of png/jpeg/gif/webp and the bytes must sniff as one of those; file 10 MiB. Upload id `[0-9a-f-]{1,40}`; name one plain component of at most 100 bytes, no control or `<>:"/\|?*`, no leading/trailing dot or blank.
- Key: `attachments/<sha256(user id) first 32 hex>/<upload_id>/<name>`, so a user only ever reads their own objects. PUT never overwrites.
- The token is held in a sensitive `HeaderValue`, never logged; its own attachment rate limiter (120/min per user).

## App side

- `aura-exec-tools::uploads`: `blob.rs`, `provision.rs` and the live smoke test go; a `hub.rs` client (`HubUploads`: gateway base URL plus a token source) replaces them. `UploadStore::with_hub`. `stage` returns the refs plus, when the hub could not store them (not signed in, `401`, `503 BLOB_NOT_CONFIGURED`, a gateway without the route, unreachable), why; the message then goes with the local copy. A hub that answers and refuses (`4xx`/`5xx` otherwise) fails staging, so the message is not sent.
- `aura-config`: `blob_token()` and the env-file search go. `BLOB_READ_WRITE_TOKEN` stays held: never exported from `.env` files, removed from the process environment, so a token left over from #902 never reaches agent shells.
- `aura-app`: the event loop installs `HubUploads` (gateway URL, zOS token or `AURA_GATEWAY_JWT`) on the agent hub; `store(hub)` uses it. Staging shows `ShowError` naming the reason when the hub could not keep the attachment, and the existing Failed outcome when it refused.
- `aura provision-private-blob` goes.

## Decisions

- Proxy through aura-gateway, not client tokens (reads of a private store need the server anyway).
- When the hub can't store (not configured, not signed in, unreachable, too old), the message still goes with the local copy and the chat shows an error; when it refuses, the message is not sent.
- Old objects from #902 under `uploads/<id>/<name>` are not migrated; the app's local copies still serve them.

## Tests

- Gateway: handler tests against a mocked Blob API and origin (axum on 127.0.0.1): store and read back, no token gives 503, no JWT 401, oversize 413, wrong type or bytes 415, bad name 400, another user's object 404, Blob refusal 502 without the body.
- App: `HubUploads` against a mocked gateway: put/get, 503 gives local-only with reason, refusal fails staging, read falls back to the hub on a local miss; aura-app staging shows the error.
