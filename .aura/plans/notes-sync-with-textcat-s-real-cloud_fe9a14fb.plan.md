---
name: Notes sync with textcat's real cloud
overview: Rebuild aura-store-notes::sync around textcat's library/changes-feed/object model with a real HTTP client, run it on its own thread from the Notes service with a per-folder switch (off by default) signed in through Aura's zOS session, and test it all against a contract-enforcing stub server.
created_at: 2026-12-09T10:57:31Z
author: d160d29ddb1b0ce3fcd7ab8f80dd142416d1ed0f3ebc3c7f51f03cb6283611a9
model: claude/claude-opus-5-5
machine: aura-rus779-d160
todos:
- id: wire
  content: 'Store: wire types, SyncCloud trait, state, conflict naming'
  status: pending
- id: engine
  content: 'Store: engine pull/scan/decide/receive/send per part 2'
  status: pending
- id: http
  content: 'Store: HttpCloud client with timeouts, headers, 6 parallel transfers'
  status: pending
- id: stub
  content: 'Store: contract-enforcing stub server and integration tests'
  status: pending
- id: ui-types
  content: 'aura-ui: SetSync/StopSync requests and Sync update'
  status: pending
- id: worker
  content: 'aura-app: sync worker thread, config (sync, device id), token from the vault, publish_auth hook'
  status: pending
- id: terminal
  content: 'Terminal: s on a root row, sync state on rows, sign-in prompt'
  status: pending
- id: ship
  content: Docs, changelog, hakari, fmt/clippy/tests, ship
  status: pending
---

# Notes sync with textcat's real cloud

Rebuild aura-store-notes::sync around textcat's library/changes-feed/object model with a real HTTP client, run it on its own thread from the Notes service with a per-folder switch (off by default) signed in through Aura's zOS session, and test it all against a contract-enforcing stub server.

## Todos

- [ ] Store: wire types, SyncCloud trait, state, conflict naming
- [ ] Store: engine pull/scan/decide/receive/send per part 2
- [ ] Store: HttpCloud client with timeouts, headers, 6 parallel transfers
- [ ] Store: contract-enforcing stub server and integration tests
- [ ] aura-ui: SetSync/StopSync requests and Sync update
- [ ] aura-app: sync worker thread, config (sync, device id), token from the vault, publish_auth hook
- [ ] Terminal: s on a root row, sync state on rows, sign-in prompt
- [ ] Docs, changelog, hakari, fmt/clippy/tests, ship

<!-- end of generated header: edit below -->

## Where it starts

`aura-store-notes::sync` has a per-file `SyncCloud` (list/get/put/delete by hash), a blake3 three-way `decide` and, from my last branch (q1515), textcat's error classes (`api.rs`) and whole-pass retry schedule (`schedule.rs`). Nothing runs sync. Aura already keeps a zOS session in its vault (`AuthManager::login_zos`, the `/login` modal), and the Notes service runs on its own thread in `aura-app/src/notes/`.

## Store crate: the pass textcat runs

`aura-store-notes::sync` is reshaped to EXP194's contract, parts 1 and 2:

- `wire.rs`: the camelCase bodies (`Library`, `FileEntry`, `ChangesPage`, `ObjectRef`, `UploadTarget`, `DownloadTarget`, `CommitEntry`, `CommitResult`).
- `cloud.rs`: the new `SyncCloud` trait, one method per route (libraries, create/delete library, changes page, upload-urls, download-urls, commit), plus `put_blobs`/`get_blobs`, which run 6 at a time.
- `state.rs`: per library `cursor`, `last_full_ms` and a `Base {version, sha256|null, local: {size, mtime}|null}` per path, kept as JSON.
- `engine/`: pull (full from 0 when the cursor is 0 or the last full read is over 10 minutes old, else incremental), scan (SHA-256, hashing only files whose size or mtime moved; a missing root skips the library), decide (textcat's table, including "no remote row but Base.version > 0: treat as new"), receive (download-urls, verified GETs, re-check stamps, atomic writes, the Notes trash for tombstones, conflict copies), send (upload-urls in 200s, re-hash before PUT, commit in 200s), then cursor = max.
- A conflict keeps this device's file at its path and writes the cloud's beside it as `<stem> (conflict <device> <YYYY-MM-DD HHMM>)<.ext>` (UTC), the device part becoming `<device> 2`, `3`... when taken. The local file goes up in the same pass with the remote version as `baseVersion`; the copy goes up next pass.
- `http.rs`: `HttpCloud`, a reqwest client (10 s connect, 300 s per request) with a current-thread tokio runtime of its own so the engine stays blocking on its thread. It sends the bearer and `x-textcat-device`, sends no auth to Blob URLs, passes upload headers on as is, and maps failures through `CloudError::from_response`.
- `#[doc(hidden)] pub mod stub`: an axum server keeping the contract in memory (token check, device header, path/hash/name rules, versions and tombstones, the global seq with a hook to land a slow commit below a cursor, pagination and limit, upload announcements with size checks, 413 too_large and quota_exceeded, download-urls 404). Compiled in per the repo rule against test features; axum is already in `aura-app`.

## Session: the Notes sync worker

- `aura-app/src/notes/sync/`: a `notes-sync` thread owned by the Notes service. It holds the token, the roots that sync and each one's schedule (`schedule::next_pass`: focused 5 s, background 60 s, 2 s after a save, 250 ms reruns, offline max(30 s, poll), 401 pauses all, a deleted library stops that root). State lives in `<data dir>/notes/sync/<root>.json`.
- `NotesConfig` gains `sync: {root -> {library id, name}}` (off by default) and a `device_id` (24 random hex characters).
- Requests: `NotesRequest::SetSync {root, library: Option<String>}` turns a root's sync on: with the library named by the folder (or the name given), picking the existing one by name or creating it. `NotesRequest::StopSync(root)` turns it off. `NotesUpdate::Sync {root, library, state}` reports Off, Linking, Syncing, Synced, Offline, SignedOut, LibraryGone or Failed.
- The token is Aura's zOS session. The event loop hands it to Notes on `NotesRequest::Open` and on every sign-in and sign-out (`publish_auth`). It is never logged. Base URL `TEXTCAT_CLOUD_API_URL` (trailing slashes trimmed), defaulting to `https://textcat-cloud.vercel.app`.
- Terminal: `s` on a root row asks for the library name (prefilled with the folder's) and turns sync on; `s` again turns it off. The row shows the state. When signed out it says so and `s` opens the zOS sign-in (email and password).

## Decisions

- **zOS sign-in is Aura's.** Notes reuses the session Aura holds in its vault (sealed store or OS keychain). Without one, it opens Aura's zOS sign-in, so signing in for Notes signs in Aura. `TEXTCAT_ZOS_API_URL` isn't honored, because the session must match Aura's zOS.
- **Tombstones go to Notes' own trash** (30 days, restorable), which plays the role of textcat's OS trash. A file is never hard-deleted.
- **Conflict copies:** textcat's naming, but a name already holding the same bytes is reused instead of adding `<device> 2`. That keeps a pass cut short from making duplicates.
- **The HTTP client lives in `aura-store-notes`** next to the engine, behind `SyncCloud`. It adds `reqwest`, `tokio` (rt), `sha2` and `futures-util`, all already in the workspace hack.
- The interim per-request backoff isn't used. textcat's whole-pass policy from q1515 stands.

## Tests

- Unit: decide table, conflict naming, pull semantics, state round trip, schedule.
- Integration (`tests/it/`), against the stub: each route and error (401, 404, 413 too_large and quota, 400 path), pagination over limit, two devices through one cloud (an edit each way, a conflict with its copy, a tombstone to the trash, a re-create over a tombstone, missing_object then rerun, the full re-read catching a slow commit, an unchanged file not re-hashed, a missing root skipped).
- aura-app: the worker links a root against the stub and syncs a file; a 401 reports SignedOut.
- `cargo test` and `cargo clippy -D warnings` for aura-store-notes, aura-ui, aura-app and aura-ui-terminal; the file size check; hakari.
