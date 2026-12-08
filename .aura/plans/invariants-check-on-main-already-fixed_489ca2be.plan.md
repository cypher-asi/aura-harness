---
name: 'Invariants check on main: already fixed'
overview: The 6 invariant violations COO2 reported were fixed on main by RUS551 (q1248), and the check passes on main as of f67601021a. Nothing in the code needs to change. The only step left is to confirm it again and report.
created_at: 2026-12-06T04:48:10Z
author: 42dfd8158d09d056ea472f6c69f30e139d196f62dc0dc3cf71fac05233109f75
model: claude/claude-opus-5-5
machine: aura-rus586-42df
todos:
- id: verify
  content: Re-run repos/aura-harness/scripts/check_invariants.sh and check_file_size.sh on latest origin/main
  status: pending
- id: report
  content: 'Report to COO2: already fixed by RUS551 in q1248, with what each violation was'
  status: pending
---

# Invariants check on main: already fixed

The 6 invariant violations COO2 reported were fixed on main by RUS551 (q1248), and the check passes on main as of f67601021a. Nothing in the code needs to change. The only step left is to confirm it again and report.

## Todos

- [ ] Re-run repos/aura-harness/scripts/check_invariants.sh and check_file_size.sh on latest origin/main
- [ ] Report to COO2: already fixed by RUS551 in q1248, with what each violation was

<!-- end of generated header: edit below -->

## What I found

The check is `repos/aura-harness/scripts/check_invariants.sh`. CI also calls it through the top-level shim `scripts/check_invariants.sh`. I ran it on current main (f67601021a, the same as `origin/main` after a fetch) and it prints "Invariant band check passed." The file-size check passes too.

I ran it again on main as it was just before q1248 (`2b902e5a53^1`) and got the 6 violations RUS560 hit:

| # | Band | Site | How q1248 (RUS551, commit ba13900256) fixed it |
|---|------|------|------|
| 1-2 | §1/§3 `.complete(` | `aura-auth/src/vault/os_keyring/worker.rs` lines 114 and 117, `reply.complete(...)` | **False positive.** This is the worker's own `Reply::complete`, not a model call, and aura-auth doesn't depend on aura-model. Only this file was added to the band's allowlist, and it is documented in `docs/invariants.md`. |
| 3-5 | §1 `Command::new("git")` | `aura-exec-merge-queue/src/start_commit.rs` lines 87, 114 and 123 | **Code fix.** `start_commit_blocking` now runs git through the declared `git.rs` (`ok_blocking`, a shared builder and the subcommand allowlist). Its tests moved to `start_commit/tests.rs`. |
| 6 | §1 `Command::new("sh")` | `aura-desktop/src/supervise/unix/relay.rs` line 115 | **Code fix.** The hit was in test code. The tests moved to `supervise/unix/relay/tests.rs`, which the band already exempts as test code. |

## What the build does

No code, check or allowlist changes. A second fix on top of RUS551's would only add churn. The build runs both checks on main again and reports. It does not ship an empty branch.
