---
name: 'Notes sync: textcat''s error contract and retry policy'
overview: Teach aura-store-notes::sync textcat's /api/v1 error contract and its whole-pass retry policy (no per-request retries), and record the choice in docs/notes.md.
created_at: 2026-12-09T10:40:34Z
author: d160d29ddb1b0ce3fcd7ab8f80dd142416d1ed0f3ebc3c7f51f03cb6283611a9
model: claude/claude-opus-5-5
machine: aura-rus779-d160
todos:
- id: api
  content: 'Add sync/api.rs: error body, ErrorCode, Route, CloudError::from_response, contract limits'
  status: pending
- id: errors
  content: Reshape CloudError into the policy's classes
  status: pending
- id: schedule
  content: 'Add sync/schedule.rs: Next and next_pass per textcat''s policy'
  status: pending
- id: engine
  content: 'Engine: end the pass on sign-out/gone/offline, typed failures, rerun_soon, size check'
  status: pending
- id: tests
  content: Tests for classification, scheduling and the engine
  status: pending
- id: docs
  content: docs/notes.md and changelog entry; fmt, clippy, test; ship
  status: pending
---

# Notes sync: textcat's error contract and retry policy

Teach aura-store-notes::sync textcat's /api/v1 error contract and its whole-pass retry policy (no per-request retries), and record the choice in docs/notes.md.

## Todos

- [ ] Add sync/api.rs: error body, ErrorCode, Route, CloudError::from_response, contract limits
- [ ] Reshape CloudError into the policy's classes
- [ ] Add sync/schedule.rs: Next and next_pass per textcat's policy
- [ ] Engine: end the pass on sign-out/gone/offline, typed failures, rerun_soon, size check
- [ ] Tests for classification, scheduling and the engine
- [ ] docs/notes.md and changelog entry; fmt, clippy, test; ship

<!-- end of generated header: edit below -->

## What exists

`aura-store-notes::sync` has the engine (`sync_root`), `reconcile::decide`, a `SyncCloud` trait and a `CloudError` with `Changed`, `SignedOut` and `Other`. Nothing in `aura-app` runs sync yet, and no HTTP client exists. Every cloud failure today becomes a per-path string, so a 401 mid-pass is retried on every remaining path.

This message is the error and retry part of the contract. The route and body shapes (libraries, changes, objects, download-urls, Blob PUT/GET) are not in the repo or this message, so the HTTP client itself stays out of this task.

## Changes

- `sync/api.rs` (new): the `{code, message}` body, an `ErrorCode` enum (`invalid`, `unauthorized`, `not_found`, `name_taken`, `too_large`, `quota_exceeded`, `internal`, `upstream`, other), a `Route` kind (library route, download-urls, account), and `CloudError::from_response(route, status, body)`, which classifies by status then code. It also holds the contract's limits: 200 items per request, 1000 entries per changes page, 26214400 bytes per object, 10 s connect, 300 s per request, 6 parallel transfers.
- `CloudError` gets the classes the policy needs: `SignedOut`, `LibraryGone`, `Offline`, `Refused { status, code, message }`, and the per-entry `Changed`, `MissingObject` and `Transfer`. `Other` goes.
- `sync/schedule.rs` (new): `Next` (`In(Duration)`, `UntilSignedIn`, `StopRoot`) and `next_pass(result, focused)`, which follows textcat: 401 stops until sign-in, 404 on a library route stops that root, offline waits max(30 s, poll), refusals wait the poll interval, and per-entry conflicts, missing objects and failed transfers rerun after 250 ms. Polls stay 5 s and 60 s; 2 s after a save is a constant.
- Engine: `SignedOut`, `LibraryGone` and `Offline` end the pass at once (paths already settled keep their base). Other failures stay per path, now typed (`Failure::Cloud` or `Failure::Local`), and `PassReport::rerun_soon()` says whether a quick rerun is due. A file over 26214400 bytes fails locally without a request.
- `docs/notes.md`: the error classes, the retry table, the decision to match textcat instead of per-request exponential backoff, and the unknowns.

## Decisions

- Match textcat's whole-pass retries, not per-request exponential backoff (COO2's instruction).
- A 400, 409, 413 or 500 on one path fails that path and the pass goes on; only sign-out, a deleted library and offline end a pass. textcat's handlers don't say which, and this keeps one bad file from blocking the rest.
- A 404 from download-urls is a missing object (rerun in 250 ms), not a deleted library.

## Tests

Unit tests for status and code classification, `next_pass` over every class, the engine ending a pass on sign-out, a quick rerun after a per-entry conflict, and an oversized file failing without a request. `cargo test -p aura-store-notes` and `cargo clippy -p aura-store-notes --all-targets -- -D warnings`.
