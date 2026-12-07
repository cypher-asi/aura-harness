---
name: Fix check_invariants violations on main
overview: Make repos/aura-harness/scripts/check_invariants.sh pass again by fixing its three §1 violations the way the invariant intends, without loosening any band.
created_at: 2026-12-07T18:45:54Z
author: bd9b1379850d74592b9836004e04eaa504fa5f15e49da7ec56d4a67254560eb5
model: claude/claude-opus-5-5
machine: aura-rus665-bd9b
todos:
- id: checks-path
  content: Point the sh band and docs row at aura-exec-merge-queue/src/checks/mod.rs
  status: pending
- id: adopt
  content: Route adopt.rs's git reads through crate::delta; drop its private git helper; update docs/script delta rows
  status: pending
- id: publish
  content: Declare build_cache/publish.rs as an exception with pinned subcommands (script band + pin check + docs row)
  status: pending
- id: verify
  content: Run check_invariants.sh, fmt, clippy, tests for aura-engine-cloud; changelog fragment; git_ship
  status: pending
---

# Fix check_invariants violations on main

Make repos/aura-harness/scripts/check_invariants.sh pass again by fixing its three §1 violations the way the invariant intends, without loosening any band.

## Todos

- [ ] Point the sh band and docs row at aura-exec-merge-queue/src/checks/mod.rs
- [ ] Route adopt.rs's git reads through crate::delta; drop its private git helper; update docs/script delta rows
- [ ] Declare build_cache/publish.rs as an exception with pinned subcommands (script band + pin check + docs row)
- [ ] Run check_invariants.sh, fmt, clippy, tests for aura-engine-cloud; changelog fragment; git_ship

<!-- end of generated header: edit below -->

## The three violations

- `aura-exec-merge-queue/src/checks/mod.rs`: `Command::new("sh")`. The queue's checks are a declared `sh` runner, but b68295b30 split `checks.rs` into `checks/`, and the allowlist still names `checks.rs`. This is a stale path, not new behavior. The fix points the band, its comment and the `docs/invariants.md` row at `checks/mod.rs`, exactly that file. No code change in the crate RUS661 is working on.
- `aura-engine-cloud/src/snapshots/adopt.rs`: a private `Command::new("git")` for `status --porcelain`, `rev-parse HEAD` and `rev-parse --show-prefix` on the hub's project. Reading the project is already the declared job of `crate::delta`. The fix adds one read helper there, run from adopt through `spawn_blocking` under the same 30 s timeout. The adopt git helper is deleted, and the delta rows in the docs and the script list `status`.
- `aura-engine-cloud/src/build_cache/publish.rs`: the runner's build-cache publisher runs `rev-parse` and `show` on the runner's clone, then `clone`, `fetch`, `checkout` and `clean` of its private cache clone, all by local path. This is new infrastructure that no declared runner covers. Per the script's own rule, it becomes a declared exception: its path goes in the band, it gets a row in `docs/invariants.md`, and a new check pins its subcommands to that set, with no dynamic arguments. The check after it works like the ones that pin `changes/mod.rs` and `build.rs`.

## Why the queue let them land

`.aura/queue-check.sh` runs fmt, clippy, the build, the tests and `check_file_size.sh`, but not `check_invariants.sh`. That script runs only in the GitHub `invariants.yml` workflow, which the queue does not wait on. The report recommends adding it as a queue step, the way the size check is run. The gates are not changed here.

## Verification

Run the script, `cargo fmt --check`, clippy and tests for `aura-engine-cloud`, then ship through the merge queue.
