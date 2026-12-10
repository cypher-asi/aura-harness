---
name: Notes sync through aura-api
overview: 'Notes sync moves from textcat''s cloud to aura-api: note records in aura-db, note contents in aura-api''s private Vercel Blob store, scoped to the signed-in zID user. The textcat client and its config are deleted. The work ships in two phases through the merge queue, with the desktop going second.'
created_at: 2026-12-10T02:35:46Z
author: ff5f27ac8dac24f008bc77063682a5fae678e87417fba8503aa7aca55a279057
machine: local
todos:
- id: p1-start
  content: git_start_task for phase 1 (aura-db + aura-api notes)
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: db-migration
  content: 'Add migrations/0005_notes.sql: note_libraries, note_files, note_objects with per-user RLS'
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: db-module
  content: aura-db src/notes/ (types, decide_commit, commit, objects, sweep) + queries.rs + TENANT_TABLES
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: db-tests
  content: aura-db live tests tests/it/notes.rs (commit, feed, conflicts, sweep, isolation) against dev Postgres
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: api-blob
  content: 'aura-api BlobStore: overwrite option on put, delete(keys) via /api/blob/delete, fake Blob support'
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: api-notes
  content: aura-api src/notes (Notes trait, PgNotes, MemoryNotes, newtypes) and AppState/app::build wiring
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: api-routes
  content: 'aura-api routes/notes: libraries, changes, commit, objects missing/PUT/GET, NotesError, GC after commit, quota'
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: api-tests
  content: 'aura-api tests/it/notes.rs: auth, semantics, limits, cross-user isolation'
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: p1-docs
  content: aura-api README Notes section and Decisions; changelog fragments for aura-api and aura-db
  status: completed
  phase: 'Phase 1: aura-db and aura-api'
- id: p1-ship
  content: fmt, clippy, tests (aura-db live, aura-api, harness aura-db dependents), file-size check, git_ship; wait for landing
  status: in_progress
  phase: 'Phase 1: aura-db and aura-api'
- id: p1-live
  content: 'Live check api.aura.ai: notes routes 401 unauthenticated, readiness state'
  status: pending
  phase: 'Phase 1: aura-db and aura-api'
- id: p2-start
  content: git_start_task for phase 2; check main for RUS822's zid_access_token, ask RUS822 if absent
  status: pending
  phase: 'Phase 2: desktop'
- id: p2-engine
  content: 'aura-store-notes sync: ApiCloud client, new SyncCloud trait, api/wire for aura-api, delete http.rs and device id'
  status: pending
  phase: 'Phase 2: desktop'
- id: p2-stub
  content: Rewrite sync stub as aura-api notes stub; port tests/it/cloud suites
  status: pending
  phase: 'Phase 2: desktop'
- id: p2-app
  content: 'aura-app: NotesSignIn pull token, aura_api_origin default https://api.aura.ai, drop zos_token/cloud_url/device_id, update tests'
  status: pending
  phase: 'Phase 2: desktop'
- id: p2-docs
  content: Rewrite docs/notes.md Sync section; harness changelog fragment
  status: pending
  phase: 'Phase 2: desktop'
- id: p2-ship
  content: fmt, clippy, tests for touched harness crates, file-size check, git_ship; wait for landing
  status: pending
  phase: 'Phase 2: desktop'
- id: report
  content: 'Report to COO2: landed phases, live checks done, what waits on RUS813/RUS822'
  status: pending
  phase: Finish
---

# Notes sync through aura-api

Notes sync moves from textcat's cloud to aura-api: note records in aura-db, note contents in aura-api's private Vercel Blob store, scoped to the signed-in zID user. The textcat client and its config are deleted. The work ships in two phases through the merge queue, with the desktop going second.

## Todos

- [x] git_start_task for phase 1 (aura-db + aura-api notes)
- [x] Add migrations/0005_notes.sql: note_libraries, note_files, note_objects with per-user RLS
- [x] aura-db src/notes/ (types, decide_commit, commit, objects, sweep) + queries.rs + TENANT_TABLES
- [x] aura-db live tests tests/it/notes.rs (commit, feed, conflicts, sweep, isolation) against dev Postgres
- [x] aura-api BlobStore: overwrite option on put, delete(keys) via /api/blob/delete, fake Blob support
- [x] aura-api src/notes (Notes trait, PgNotes, MemoryNotes, newtypes) and AppState/app::build wiring
- [x] aura-api routes/notes: libraries, changes, commit, objects missing/PUT/GET, NotesError, GC after commit, quota
- [x] aura-api tests/it/notes.rs: auth, semantics, limits, cross-user isolation
- [x] aura-api README Notes section and Decisions; changelog fragments for aura-api and aura-db
- [~] fmt, clippy, tests (aura-db live, aura-api, harness aura-db dependents), file-size check, git_ship; wait for landing
- [ ] Live check api.aura.ai: notes routes 401 unauthenticated, readiness state
- [ ] git_start_task for phase 2; check main for RUS822's zid_access_token, ask RUS822 if absent
- [ ] aura-store-notes sync: ApiCloud client, new SyncCloud trait, api/wire for aura-api, delete http.rs and device id
- [ ] Rewrite sync stub as aura-api notes stub; port tests/it/cloud suites
- [ ] aura-app: NotesSignIn pull token, aura_api_origin default https://api.aura.ai, drop zos_token/cloud_url/device_id, update tests
- [ ] Rewrite docs/notes.md Sync section; harness changelog fragment
- [ ] fmt, clippy, tests for touched harness crates, file-size check, git_ship; wait for landing
- [ ] Report to COO2: landed phases, live checks done, what waits on RUS813/RUS822

<!-- end of generated header: edit below -->

## How Notes sync works today

The desktop's sync engine lives in `repos/aura-harness/crates/store/aura-store-notes/src/sync/` and is a rebuild of `textcat-sync`. Each synced root is linked to a cloud library found by name. A pass reads the library's changes feed (a per-path version and seq, with tombstones), scans the folder and decides each path against the last state both sides agreed on (`decide.rs`, `Base`). It then downloads, writes conflict copies, moves tombstoned files to the Notes trash, and commits uploads and deletes with `base_version` optimistic concurrency. Contents are content-addressed by SHA-256.

The only textcat-specific part is the cloud. That covers `http.rs` (the `HttpCloud` client, `TEXTCAT_CLOUD_API_URL`, the `x-textcat-device` header and presigned Blob URLs), `api.rs` and `wire.rs` (textcat's error and body shapes), `stub/` (a textcat test double), and in aura-app the zOS token push (`notes::zos_token`, `Input::SignIn`), `NotesPaths::cloud_url` and the config's `device_id`.

That engine fits how notes work here: plain files in folders, edited on several devices, an edit beating a delete, and conflicts keeping both sides. **Decision: keep the engine and its sync model unchanged, and give aura-api a contract the engine can drive directly.** Only the transport is rebuilt.

## Phase 1: aura-db and aura-api

### aura-db: a notes schema

Add the new migration `repos/aura-db/crates/aura-db/migrations/0005_notes.sql`. It holds three tables, each with RLS enabled and forced, under a policy of `org_id = aura_current_org() AND user_id = aura_current_user()`. Notes are scoped to the user, not just the org, so a shared org later still keeps them private.

- `note_libraries` has the columns `(org_id, user_id, library_id, name, seq, created_at)`. Its primary key is `(org_id, user_id, library_id)`, and `UNIQUE (org_id, user_id, name)` enforces one library per folder name. `seq` is the library's last commit number.
- `note_files` has the columns `(org_id, user_id, library_id, path, version, sha256, size, seq, updated_at)`, with primary key `(…, library_id, path)` and a foreign key to its library (ON DELETE CASCADE). A null `sha256` marks a tombstone. It has a feed index on `seq` and a partial index on `sha256`.
- `note_objects` has the columns `(org_id, user_id, sha256, size, stored, touched_at)`, with primary key `(org_id, user_id, sha256)`. It records which contents this user holds in Blob.
- The CHECKs mirror the boundary rules: hashes match lowercase hex of length 64, a path is 1 to 1024 characters, a name is 1 to 120, and version and seq are positive.

A new module, `src/notes/`, has `mod.rs` for the types and reads, `commit.rs`, and `objects.rs`. Its statements go in `queries.rs`, and the new tables are added to `TENANT_TABLES` so the scoping test covers them. Every function takes a `TenantTx`:

- `note_libraries` and `ensure_note_library(name)` work as find-or-create. The insert uses `ON CONFLICT DO NOTHING`, then the row is selected, so two devices linking the same folder name at once meet on one library.
- `note_changes(library, since, limit)` returns rows with seq above `since`, in seq order, with `more`. It returns `None` for a library the caller doesn't have.
- `commit_notes(library, changes)` locks the library row with `FOR UPDATE`, reads the current rows for the batch's paths, and locks the batch's stored objects `FOR SHARE`. It decides each entry with a pure `decide_commit` function, which `MemoryNotes` shares and which is unit-tested on its own. It then upserts the accepted rows and moves the library's seq. The textcat semantics are kept: `ok {version, seq}`, `conflict {current}`, `missing_object`, and a delete of a path with no row is `ok` with version 0. Because commits to a library are serialized by the row lock, seq values become visible in order, and a version race can't lose a write.
- The object helpers are `held_note_objects`, `note_object`, `touch_note_object` (an upsert that sets `touched_at = now()`), `mark_note_object_stored`, `note_bytes_used`, `sweep_note_objects(grace, limit)` (unreferenced, untouched for the grace period, `FOR UPDATE SKIP LOCKED`) and `delete_note_objects`.

Live tests go in `tests/it/notes.rs` and use `TestDb`. They cover commit and feed paging, conflict and missing objects, tombstones, the sweep skipping referenced and recently touched objects, and isolation. Isolation means two users in different orgs, and a second user forged into the same org, each seeing nothing of the other's notes, by partition name or otherwise. They run locally against the dev Postgres, `AURA_DB_TEST_URL=postgres://aura:aura@127.0.0.1:5432/aura`, which is already running in Docker. The ASSIGNED codes are untouched, because these are real tables and not keyed rows.

### aura-api: the notes routes

Every notes route takes the zauth bearer through `Caller`. It resolves the tenant with `accounts.sign_in`, so there's no separate sign-in step and no 404 ambiguity, and it answers with `Cache-Control: no-store`. Another user's library or object is always 404 `NOT_FOUND`, never 403, so ids leak nothing.

| Route | What |
|---|---|
| `GET /v1/notes/libraries` | `{"libraries":[{"library_id","name","created_at_ms"}]}` |
| `POST /v1/notes/libraries` | `{"name"}`; find-or-create by name: 200 existing, 201 new |
| `GET /v1/notes/libraries/{id}/changes?since=&limit=` | `{"entries":[{"path","sha256","size","version","deleted","seq","updated_at_ms"}],"cursor","more"}`; limit 1 to 1000 |
| `POST /v1/notes/libraries/{id}/commit` | `{"entries":[{"path","base_version","sha256"?,"deleted"?}]}`, at most 200 with no repeated path; per-entry results; atomic |
| `POST /v1/notes/objects/missing` | `{"hashes":[…]}` at most 200, answers `{"missing":[…]}` |
| `PUT /v1/notes/objects/{sha256}` | Raw bytes; the body must hash to the path; 201 stored, 200 already held |
| `GET /v1/notes/objects/{sha256}` | The bytes if this user holds them, else 404 |

The code layout:

- `src/notes/` holds the `Notes` trait, `PgNotes` over the aura-db functions, `MemoryNotes` for tests (`#[doc(hidden)]`), and the newtypes `LibraryName`, `NotePath` and `Sha256`, which apply the textcat path rules.
- `src/routes/notes/` holds `mod.rs`, `objects.rs` and `error.rs`. `NotesError` follows `RelayError`'s shape and adds the codes `INVALID_REQUEST`, `TOO_LARGE`, `HASH_MISMATCH` and `QUOTA_EXCEEDED`.
- `AppState` gets `notes: Arc<dyn Notes>`, and `app::build` wires `PgNotes`.

The JSON routes sit under the 1 MiB body limit. The object PUT joins the upload routes and is read with a bound at the host's `file_limit`: 4 MiB on Vercel, 10 MiB as a server.

Contents are stored in Blob at `notes/<owner>/<sha256>`. The owner is the same SHA-256 prefix of the zID identity that `uploads::owner` gives, so Blob keeps users apart too. Two changes to `src/blob/`:

- `BlobStore::put` takes an overwrite choice. Note objects allow overwrite, since identical bytes under one hash are harmless and it makes a retried PUT safe. Uploads keep never overwriting.
- A `BlobStore::delete(keys)` is added, following `@vercel/blob`'s `del`: a `POST` to `https://vercel.com/api/blob/delete` with `{"urls":[…]}` and the usual headers. It is checked against the fake Blob in the tests.

An empty file (size 0) never touches Blob: its row is marked stored, and GET answers with empty bytes.

The PUT sequence is: touch the object row and commit; if it isn't already stored, check the quota, put it to Blob, then mark it stored. A crash in between leaves an unstored row, which reads as missing, so the client puts it again.

Garbage collection runs after a commit that wrote anything, best-effort. It sweeps up to 100 of the user's objects that no file row references and that haven't been touched for an hour, deletes them from Blob, then deletes their rows in the same transaction. A failure is logged and never fails the commit. A sweep and a concurrent PUT or commit can't lose data for three reasons:

- A PUT touches its row before it uploads, and a touched row stays outside the grace window.
- A commit holds `FOR SHARE` locks on the objects it references, and the sweep skips locked rows.
- A sweep removes the Blob object before it deletes the row, so a later upload always lands after it.

The quota is 512 MiB of stored bytes per user (`QUOTA_EXCEEDED`, 413), as textcat had.

The router tests go in `tests/it/notes.rs`, using `MemoryNotes`, `FakeAccounts` and `fake_blob`:

- A request with no bearer or a refused bearer gets 401.
- Library find-or-create works by name.
- Commit, feed and paging work.
- A stale base gets a conflict, and an unknown object gets `missing_object`.
- A tombstone works, and so does deleting a path that was never there.
- Objects cover a hash mismatch, too large, the quota, the empty object, and PUT being idempotent.
- The sweep deletes from fake Blob.
- Isolation: user B gets 404 on A's library list, changes, commit and object GET, and B's PUT of the same hash never makes it readable from A's side.

Unit tests cover the newtypes and `decide_commit`.

### Docs and the phase 1 checks

`repos/aura-api/README.md` gets a Notes section: the routes, the storage, ownership, limits, and a Decisions part covering the sync model, conflicts, find-or-create, GC, the quota and the 4 MiB limit. The routes table, the `lib.rs` and `routes/mod.rs` module docs, and the readiness and "What must be in place" text that names the needed tables are updated too. Changelog fragments go in `repos/aura-api/changelog.d/` and `repos/aura-db/changelog.d/`, named after the branch.

Before shipping, I run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` in `repos/aura-db` (with `AURA_DB_TEST_URL` set so the live tests run) and in `repos/aura-api` (with `SQLX_OFFLINE=true`, as the queue does), plus `bash repos/aura-harness/scripts/check_file_size.sh`. The harness depends on aura-db, so I also run `cargo clippy` and `cargo test` for its aura-db dependents.

## Phase 2: desktop

This starts only after phase 1 has landed.

**Token.** RUS822's plan removes Notes' zOS token and adds `AuthManager::zid_access_token(margin)`, which refreshes the 15-minute zID token. Notes switches from push to pull:

- A `NotesSignIn` trait in aura-app's notes module, `fn access_token(&self) -> Option<Zeroizing<String>>`, is called by the worker before each pass on its own thread.
- The aura-app implementation calls RUS822's API through a tokio `Handle`.
- `NotesHandle::set_sign_in(token)` becomes `sign_in_changed()`, a wake-up that carries no token. The two event-loop call sites are updated (`event_loop/auth.rs`, `ui_events/places.rs`).

If RUS822's API isn't on main when phase 2 starts, I'll ask RUS822 for the exact signature. Meanwhile the implementation answers `None`, which shows "sign in to sync" with nothing sent. I'll ask RUS822 to fill in that one function in their branch, and report it as unchecked. I won't touch their sign-in code.

**Origin.** `aura-config`'s `aura_api_env` gains `DEFAULT_AURA_API_URL = "https://api.aura.ai"` and `aura_api_origin()`, which returns `AURA_API_URL` when set and the default otherwise. Notes uses it. The README's reason for having no default was that the domain couldn't be known, and it now is. The existing `aura_api_url()` and its callers (uploads, phone link) are left as they are to stay out of RUS822's files, and I'll flag this in the report.

**Engine and client.** In `aura-store-notes/src/sync`:

- `http.rs` is deleted, and `client.rs` adds `ApiCloud`, with the same blocking-over-its-own-runtime design and a 60 s timeout.
- `SyncCloud` becomes `libraries`, `create_library` (find-or-create), `changes`, `missing_objects`, `put_objects`, `get_objects` and `commit`. `delete_library`, the presigned targets, the device header and the device argument on commit are dropped.
- `send.rs` and `receive.rs` follow the new trait, and the rest of the engine is unchanged.
- `api.rs` maps aura-api's error codes. `UNAUTHORIZED` maps to `SignedOut`. `AUTH_UNAVAILABLE`, `DATABASE_UNAVAILABLE`, 408, 502, 503 and 504 map to `Offline`. A 404 maps to `LibraryGone` on a library route and to `MissingObject` on an object GET. Everything else is `Refused { status, code: String, message }`.
- `wire.rs` takes the snake_case bodies, and `MAX_OBJECT_BYTES` becomes 4 MiB, the Vercel limit. A larger file fails locally with a clear message while the rest of the root syncs.
- `naming::is_device_id`, `config.device_id` and the textcat wording in this module's docs are removed.
- `stub/` is rewritten as a stub of aura-api's notes routes, with bearer checks and objects served through itself.
- `tests/it/cloud/*` are ported to it, and the pass and conflict suites stay as they are.

The Cargo comments that mention textcat's cloud are updated.

**aura-app.** In `notes/mod.rs`, `cloud_url` becomes `api_origin`, and `zos_token` and `Input::SignIn(token)` are removed. `notes/sync/worker.rs` fetches a token per pass and builds `ApiCloud`. In `notes/sync_requests.rs` and `config.rs`, the device id goes away. Old `config.json` files that still carry `device_id` keep loading, because serde ignores unknown fields; no migration is needed. `notes/tests/sync.rs` moves to the new stub and a fake `NotesSignIn`.

`notes/textcat.rs` stays. It is the one-time local import of textcat's folders and settings, not sync, and existing textcat cloud notes aren't migrated.

**Docs.** The Sync section of `docs/notes.md` is rewritten for aura-api and zID. The textcat cloud contract section and the decisions about matching textcat's load are removed. Changelog fragments go in `repos/aura-harness/changelog.d/` and, if the aura-api README's desktop note changes, in `repos/aura-api/changelog.d/`.

**Phase 2 checks.** In `repos/aura-harness`, I run `cargo fmt`, then `cargo clippy` and `cargo test` for `aura-store-notes`, `aura-config` and `aura-app`, then the file-size check, and ship.

## Live checks against https://api.aura.ai

Today `/health` answers 200. `/health/ready` reports `"accounts": "find the user"`, meaning the schema is missing until RUS813's startup migrations land, and uploads are configured.

After phase 1 lands and deploys, I'll check that `GET /v1/notes/libraries` answers 401 without a token, which proves the routes are deployed, and that `/health/ready` is unchanged.

The signed-in round trip can only run once both of these are true:

- RUS813's migrations have created the tables, including `0005_notes`.
- A zID token is available. That needs RUS822's client and a throwaway identity, as in their live check, with its sessions revoked afterwards.

Whatever couldn't run will be reported by name.

## What could go wrong

- **RUS813's change conflicts.** It touches aura-api's startup and the "No migrations" decision in the README. The merge queue orders the two changes, and I resolve conflicts on my branch.
- **RUS822's change conflicts.** Phase 2 edits the same two event-loop lines RUS822 removes. Whoever lands second resolves.
- **Blob's delete endpoint.** It is taken from `@vercel/blob`'s source and can't be checked live without the Blob token. GC failures are logged and never fail a commit.
- **Vercel's body limit.** It caps a synced file at 4 MiB, where textcat allowed 25 MiB. This is stated in the README and the docs.
