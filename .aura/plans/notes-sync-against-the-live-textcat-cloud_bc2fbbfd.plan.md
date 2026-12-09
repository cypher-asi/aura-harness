---
name: Notes sync against the live textcat cloud
overview: Ship the three textcat-parity fixes and the ignored live tests that are already built. Then, once zOS is out of maintenance, run Aura alone and Aura beside textcat's own engine against the real cloud in throwaway libraries, fix anything that differs, delete the test libraries and record what was confirmed.
created_at: 2026-12-09T22:42:40Z
updated_at: 2026-12-09T23:17:17Z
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
- id: docs
  content: Update docs/notes.md Sync section with confirmed facts and the token lifetime
  status: completed
- id: checks-ship
  content: Bad-token test checks the real token first; fmt, clippy, tests, file size; git_ship
  status: in_progress
- id: run-live
  content: When zOS is up (until 00:40 UTC), run the live tests; fix differences on a new branch
  status: in_progress
- id: interop
  content: 'Run the /tmp interop binary: Aura beside textcat''s Engine on a second test library'
  status: pending
- id: cleanup
  content: Confirm no aura-sync-test- library remains in the cloud
  status: pending
---

# Notes sync against the live textcat cloud

Ship the three textcat-parity fixes and the ignored live tests that are already built. Then, once zOS is out of maintenance, run Aura alone and Aura beside textcat's own engine against the real cloud in throwaway libraries, fix anything that differs, delete the test libraries and record what was confirmed.

## Todos

- [x] Start a background check of zosapi.zero.tech every 5 min for up to 2 h
- [x] git_start_task notes-sync-live-cloud
- [x] Sync scan skips node_modules and target folders, with a stub test
- [x] Scan leaves files over 25 MiB unread and alone, with a stub test
- [x] conflict_name cleans device names like textcat's conflict_path, with table tests
- [x] Add ignored live tests in tests/it/cloud/live/ (round trip and bad token)
- [x] Update docs/notes.md Sync section with confirmed facts and the token lifetime
- [~] Bad-token test checks the real token first; fmt, clippy, tests, file size; git_ship
- [~] When zOS is up (until 00:40 UTC), run the live tests; fix differences on a new branch
- [ ] Run the /tmp interop binary: Aura beside textcat's Engine on a second test library
- [ ] Confirm no aura-sync-test- library remains in the cloud

<!-- end of generated header: edit below -->

## Where things stand

Branch `aura/notes-sync-live-cloud-809217ca` has one commit (`e1de7e1bb`), plus uncommitted edits to `docs/notes.md` and a changelog entry. Everything below is already done and checked:

- **Folders and dot-files.** The sync scan (`crates/store/aura-store-notes/src/sync/engine/scan.rs`) skips the folders textcat skips: `node_modules`, `target` and `.git`.
- **Large files.** A file over 25 MiB is never read. It is failed locally, with no rerun and no conflict copy.
- **Paths not walked.** In `engine/mod.rs`, `passed_over` leaves alone a path that is on disk but that the scan doesn't walk. This fixed a real bug: a dot-file the cloud sent would have been deleted from the cloud on the next full read.
- **Conflict names.** `naming::conflict_name` now cleans the device name with textcat's rules, through the new `conflict_device`.
- **Tests.**
  - Stub tests in `tests/it/cloud/skipped.rs`; three of the four fail without the fix.
  - Ignored live tests in `tests/it/cloud/live/` (`live_round_trip` and `live_bad_token_signs_out`).
  - A scratch interop binary, built at `/tmp/aura-textcat-interop`, that drives Aura and textcat's own `Engine` on one throwaway library.
- **Checks.** `cargo clippy -p aura-store-notes --all-targets -D warnings`, `cargo test -p aura-store-notes` (62 passed, 3 ignored) and the file size check are all clean.

The live run is blocked by zOS, not by the sign-in. `zosapi.zero.tech` has answered 503 with Heroku's maintenance page since 22:39 UTC, and it still did at 23:16. Every textcat cloud call therefore answers 503 `upstream`, with a real token or a garbage one. Aura reads that as offline, and this was confirmed live. The user's token is valid until 2027-12-01, so the user has nothing to do.

## Step 1: Ship what is built

Ship the fixes now so they land whether or not zOS comes back during this task.

- In `tests/it/cloud/live/scenarios.rs`, make `live_bad_token_signs_out` first check the real token. If that call answers `Offline`, it fails saying zOS is down, rather than with a confusing `SignedOut` mismatch.
- Commit the docs section "Checked against textcat and its live cloud" and `changelog.d/notes-sync-live-cloud-809217ca.md`. The section covers the source comparison, the token lifetime of about 366 days, 401 on expiry, and a zOS outage giving 503, which reads as offline.
- Run `cargo fmt`, clippy, tests and `scripts/check_file_size.sh`, then `git_ship`.

## Step 2: Wait for zOS, then run live

Check `zosapi.zero.tech/api/users/current` every 30 s in short foreground loops, each under 10 minutes, until 00:40 UTC. That is two hours after the outage was first seen. Once it answers anything but 503:

- Run `live_bad_token_signs_out`, then `live_round_trip`, with `AURA_NOTES_LIVE_TOKEN` filled from the keyring inside the same shell command. The round trip covers create, edit, rename, delete, a conflict, a file of exactly 25 MiB, and a file over the limit.
- Run `/tmp/aura-textcat-interop/target/debug/aura-textcat-interop` with the same variable. It covers the same steps between Aura and textcat's engine in both directions, and checks that the conflict copy names match.
- Both delete their library themselves. Afterwards, list the libraries and confirm that no `aura-sync-test-` library is left.
- Fix any difference on a fresh branch (`git_start_task`), add a stub test that fails without the fix, record the confirmed facts in `docs/notes.md`, and ship.

If zOS is still down at 00:40 UTC, stop waiting. Report that the round trip is unverified because of zOS maintenance, and give the exact command to run it later.

## Decisions

- Ship the fixes before the live run: they come from textcat's source and don't depend on it.
- Leave the interop binary out of the repo, since it depends on a textcat checkout this repo doesn't own.
