---
name: Notes sync against the live textcat cloud
overview: Run Aura's Notes sync, and textcat's own sync engine beside it, against the real textcat cloud in a throwaway library; fix the differences already found by reading textcat's source and any the live run turns up; record the sign-in lifetime and expiry behaviour in docs/notes.md; delete the test library and ship through the merge queue.
created_at: 2026-12-09T22:42:40Z
author: 809217cac14864652b04961ffb986a9b2463138645b0ebb29ef391808ba319db
machine: local
todos:
- id: zos-wait
  content: Start a background check of zosapi.zero.tech every 5 min for up to 2 h
  status: completed
- id: branch
  content: git_start_task notes-sync-live-cloud
  status: completed
- id: fix-skip-dirs
  content: Sync scan skips node_modules and target folders, with a stub test
  status: completed
- id: fix-too-large
  content: Scan leaves files over 25 MiB unread and alone, with a stub test
  status: completed
- id: fix-conflict-name
  content: conflict_name cleans device names like textcat's conflict_path, with table tests
  status: completed
- id: live-test
  content: Add ignored live tests in tests/it/cloud/live/ (round trip and bad token)
  status: completed
- id: run-live
  content: Run the live tests against the real cloud once zOS is up; fix differences
  status: in_progress
- id: interop
  content: Run Aura beside textcat's Engine on a second test library from a /tmp scratch crate
  status: pending
- id: cleanup
  content: Confirm no aura-sync-test- library remains in the cloud
  status: pending
- id: docs
  content: Update docs/notes.md Sync section with confirmed facts and the token lifetime
  status: pending
- id: checks-ship
  content: Changelog entry, fmt, clippy, tests, file size check, git_ship
  status: pending
---

# Notes sync against the live textcat cloud

Run Aura's Notes sync, and textcat's own sync engine beside it, against the real textcat cloud in a throwaway library; fix the differences already found by reading textcat's source and any the live run turns up; record the sign-in lifetime and expiry behaviour in docs/notes.md; delete the test library and ship through the merge queue.

## Todos

- [x] Start a background check of zosapi.zero.tech every 5 min for up to 2 h
- [x] git_start_task notes-sync-live-cloud
- [x] Sync scan skips node_modules and target folders, with a stub test
- [x] Scan leaves files over 25 MiB unread and alone, with a stub test
- [x] conflict_name cleans device names like textcat's conflict_path, with table tests
- [x] Add ignored live tests in tests/it/cloud/live/ (round trip and bad token)
- [~] Run the live tests against the real cloud once zOS is up; fix differences
- [ ] Run Aura beside textcat's Engine on a second test library from a /tmp scratch crate
- [ ] Confirm no aura-sync-test- library remains in the cloud
- [ ] Update docs/notes.md Sync section with confirmed facts and the token lifetime
- [ ] Changelog entry, fmt, clippy, tests, file size check, git_ship

<!-- end of generated header: edit below -->

## What the research found

Aura's sync (`crates/store/aura-store-notes/src/sync`, worker in `crates/surface/aura-app/src/notes/sync`) was rebuilt from a survey of textcat and only tested against `sync::stub`. Now textcat's real source is readable at `/home/n3o/code/textcat` (HEAD `a1ca4a1`), both the Rust client and engine (`crates/textcat-sync`) and the cloud's route handlers (`cloud/src`). The wire contract in `sync::wire` and `sync::api` matches the route handlers: same bodies, error codes, limits and status classes. `decide::decide` gives the same answer as textcat's `reconcile::decide` in every case, including its `Forget`.

The user's zOS session is in the OS keyring (`secret-tool lookup service aura username credentials`). Its JWT claims, read without printing the token, show `iat` 2026-11-30 18:06 UTC and `exp` 2027-12-01 00:06 UTC, so **a zOS sign-in lasts about 366 days**. Nothing in Aura refreshes it. When it expires, zOS refuses it (401 or 403), the cloud turns that into 401 `unauthorized`, and Aura's `CloudError::SignedOut` pauses every root until the token changes.

A read-only `GET /api/v1/me` against `https://textcat-cloud.vercel.app` just now returned **503 `upstream` "ZOS could not check your sign-in (503)"**, for a real token and a garbage token alike. That is because `zosapi.zero.tech` is serving an "Offline for Maintenance" page. That already confirms one row live: Aura classes that answer as `Offline` and retries every max(30 s, poll). But no create, edit or conflict test can run until zOS is back.

### Differences found by reading textcat's source

- **Skipped folders.** textcat's sync walk leaves out `node_modules`, `target` and `.git` (`SKIPPED_DIRECTORIES`) as well as dotfiles. Aura's scan goes through `tree::list`, which skips only dotfiles and temp names. So Aura would upload a `node_modules` or `target` tree that a textcat device then downloads and never scans again.
- **Files over 25 MiB.** textcat's scan never reads these. It marks them skipped and leaves the path alone. Aura reads and hashes the whole file on every pass, then fails it in `send`. If the cloud changed meanwhile, Aura can also write a conflict copy, which textcat never does.
- **Device names in conflict copies.** textcat's `conflict_path` drops control characters and `/ \ : ( )`, keeps 40 characters, trims, falls back to `device`, and applies all this to `"{device} {n}"` for the numbered retries. Aura's `naming::conflict_name` replaces only `/`, `\` and control characters with `-` and has no length cap. With some hostnames the two apps name the same conflict differently.

## How the live run stays safe

The run never touches the user's notes or cloud libraries.

- Every local folder is a `tempfile` directory.
- The run makes one library, named `aura-sync-test-<16 random hex>`, and stops if a library with that name already exists.
- It only calls `changes`, `commit` or `delete_library` on the id it created itself. A guard deletes that library on drop, and the run checks `libraries()` afterwards to confirm it is gone.
- The token goes into the test only through the `AURA_NOTES_LIVE_TOKEN` environment variable, filled from the keyring in the same shell command. It is never echoed, logged or committed.
- textcat isn't running on this machine and `~/textcat` doesn't exist. Another signed-in textcat device could clone the test library into its `~/textcat` during the few minutes it exists. The clear name keeps that harmless, and the report will mention it.

## Phase 1: Wait for zOS, and fix what the source comparison found

A background loop checks `zosapi.zero.tech/api/users/current` every 5 minutes, for up to 2 hours. It is up again once the answer is anything but 503. Meanwhile, on a fresh branch:

- In `sync/engine/scan.rs`, skip folders named `node_modules` and `target` at any depth (dot-folders are already skipped). Keep the list as a constant in `sync::api` next to the other textcat limits.
- Also in the scan, stop reading files larger than `MAX_OBJECT_BYTES`. They go in a too-large list, and `plan` fails them with a local "over the cloud's limit" failure that doesn't rerun the pass, so the path is left alone as textcat leaves it. The size check in `send.rs` stays only as a guard.
- In `naming::conflict_name`, clean the device name the way textcat's `conflict_path` does, and apply that to the numbered `"{device} {n}"` form too. Table tests use textcat's own examples.
- Add stub tests in `tests/it/cloud/`: a `node_modules/x.md` and a `target/y` are never uploaded, and a sparse 26 MiB file is never read, uploaded or given a conflict copy, even when the cloud has a newer version.

## Phase 2: An Aura-only live test, kept in the repo

Add `tests/it/cloud/live/mod.rs` and `scenarios.rs`, wired in `tests/it/cloud/mod.rs`. Each test is `#[ignore]`d, with a reason naming `AURA_NOTES_LIVE_TOKEN`. CI never runs them, and they pass trivially when the variable is unset. They use the existing `Device::with_cloud` helper, with an `HttpCloud` per device that has its own device id, against `TEXTCAT_CLOUD_API_URL` or the default URL.

One test, `live_round_trip`, runs these steps in order on one test library with two Aura devices A and B:

- **Create.** A adds a note, a nested note and a non-ASCII name. The cloud rows have the right SHA-256, size and version 1. B gets identical bytes.
- **Edit.** A edits; the row goes to version 2 and B gets the new bytes.
- **Rename.** A renames. The cloud has a tombstone at the old path and version 1 at the new one. B's old file goes to the Notes trash.
- **Delete.** B deletes; the cloud holds a tombstone and A's copy goes to the trash.
- **Conflict.** Both edit the same note, A syncs first, then B. B keeps its file and writes A's beside it under textcat's conflict name. After both settle, the two devices and the cloud agree.
- **Large file.** A 20 MiB file round-trips, checked by hash. A 26 MiB file makes no request.
- **Clean-up.** The library is deleted, and `libraries()` no longer lists it.

A second test, `live_bad_token_signs_out`, checks that a garbage token, and the real token with its signature changed, both give `CloudError::SignedOut`. That is the path an expired token takes.

Run with: `AURA_NOTES_LIVE_TOKEN=$(…keyring…) cargo test -p aura-store-notes --test it cloud::live:: -- --ignored --nocapture`.

## Phase 3: Aura beside textcat's own engine (not committed)

A scratch crate in `/tmp/aura-textcat-interop` depends by path on `aura-store-notes` and on `/home/n3o/code/textcat/crates/textcat-sync`, with `CARGO_TARGET_DIR` set under `/tmp`. If the build needs textcat's lockfile, a copy goes into the scratch folder; the textcat checkout is never written to. It drives one Aura device and one textcat `Engine` on a second fresh test library:

- The textcat engine gets `StateDb::open` in a temp folder, a `RemoveFile` closure that moves files into a temp folder (never the system trash), a token closure, and a single `SyncLink`, driven with `pass_now`.
- It repeats create, edit, rename, delete, conflict and the 20 MiB file in both directions.
- It compares the bytes on each side, the cloud rows each engine committed, and the conflict copy names each engine chose for the same device name.
- Then it deletes the library.

Any difference this turns up gets fixed in Aura, with a stub test that fails without the fix.

## Phase 4: Docs, checks and shipping

- **`docs/notes.md`.** Under Sync, replace the Unknowns line with what was confirmed and when:
  - the deployment matches the `a1ca4a1` contract (or what differed);
  - the zOS token lasts about 366 days and isn't refreshed;
  - expiry and revocation give 401, then "sign in to sync";
  - a zOS outage gives 503 `upstream`, then offline.

  Also add the skipped folders, the too-large rule, the device-name rule, how to run the live test, and a note in "Where it comes from" that sync was checked against textcat-sync's source.
- **Changelog.** Add `repos/aura-harness/changelog.d/<branch suffix>.md`.
- **Checks.** From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-store-notes --all-targets -- -D warnings` (and `-p aura-app` if it is touched), `cargo test -p aura-store-notes`, and `bash scripts/check_file_size.sh`.
- **Ship.** Run `git_ship`.

If zOS is still down at the end of the wait, Phases 1 and 2 still ship and the report names the blocker. That needs nothing from the user: zOS itself is offline, and the sign-in is fine. The report then gives the one command to run the live test once zOS is back.

## Decisions

- The live test reads the token from an environment variable rather than opening Aura's vault, so the test crate stays free of `aura-auth` and the keyring.
- Folders textcat skips are skipped by sync only. The Notes list still shows `node_modules` and `target`; changing the list is outside this task.
- The textcat interop crate is a one-off tool outside the repo. Committing it would make this repo depend on a checkout it doesn't own.
