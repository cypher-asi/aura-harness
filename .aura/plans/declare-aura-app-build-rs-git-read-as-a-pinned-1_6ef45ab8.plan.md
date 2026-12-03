---
name: Declare aura-app build.rs git read as a pinned §1 exception
overview: Make scripts/check_invariants.sh pass on main again by declaring the read-only `git` call in aura-app's build script as a narrow §1 exception, pinned to that one file and its exact read-only calls, and documenting it in docs/invariants.md.
created_at: 2026-12-03T17:53:51Z
author: 66c608f53356f7608610fb7e6c3303926a2f22f9015305bc5fce570f4bf43a15
model: claude/claude-opus-5-5
machine: aura-rus296-66c6
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: band
  content: Allow crates/surface/aura-app/build.rs in the §1 git band and document it in the script comment
  status: pending
- id: pin
  content: 'Add the build.rs check: one Command::new("git"), no literal .arg, only the three read-only git(&[..]) calls'
  status: pending
- id: comment
  content: Note the exception on the git helper in build.rs
  status: pending
- id: docs
  content: Add rows to both tables in docs/invariants.md and a changelog.d fragment
  status: pending
- id: verify
  content: Run the invariants script, negative tests, fmt, clippy and tests for aura-app
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Declare aura-app build.rs git read as a pinned §1 exception

Make scripts/check_invariants.sh pass on main again by declaring the read-only `git` call in aura-app's build script as a narrow §1 exception, pinned to that one file and its exact read-only calls, and documenting it in docs/invariants.md.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Allow crates/surface/aura-app/build.rs in the §1 git band and document it in the script comment
- [ ] Add the build.rs check: one Command::new("git"), no literal .arg, only the three read-only git(&[..]) calls
- [ ] Note the exception on the git helper in build.rs
- [ ] Add rows to both tables in docs/invariants.md and a changelog.d fragment
- [ ] Run the invariants script, negative tests, fmt, clippy and tests for aura-app
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What fails and why

`bash scripts/check_invariants.sh` (run from `repos/aura-harness`) reports one violation on main: the §1 band for `Command::new("git")` hits `crates/surface/aura-app/build.rs:62`. Commit b08b7cb78 added it so boot records carry the commit they were built from: `stamp_commit` runs `git rev-parse --short=12 HEAD` to set `AURA_GIT_SHA` (read by `option_env!` in `aura-app/src/event_loop/cloud/boot/record.rs` and `aura-agent-trace/src/bundle.rs`), then `git symbolic-ref -q HEAD` and `git rev-parse --git-path <ref>` to find the files to watch with `cargo:rerun-if-changed`. An `AURA_GIT_SHA` set in the environment skips git entirely.

§1 says each agent's kernel is the sole external gateway: every runtime `git` process must be the kernel-mediated `GitExecutor` or a declared, read-only or local-only infrastructure exception, so that what an agent does to a repo is recorded and held to policy. The band exists so that no runtime code path can run git behind the kernel's back.

## Decision: a pinned exception, not a rewrite

A build script is not runtime code. Cargo runs it while compiling; no agent, tool or session can reach it, and these three calls only read the repository the binary is built from. That is outside what §1 protects, so a declared exception is fair, as long as it stays as narrow as the case.

The alternative, reading `.git/HEAD`, `packed-refs` and loose refs by hand, would reimplement git: worktrees (which this project uses heavily, `.git` as a `gitdir:` file with refs in the common dir), packed refs and reftable would each need handling, and a mistake silently stamps the wrong commit or stops the rebuild. Calling git is the correct tool here.

To keep the invariant meaningful the exception is pinned three ways:

- The §1 git band allows exactly `crates/surface/aura-app/build\.rs`, not build scripts in general (a `build\.rs` suffix would also exempt `aura-engine/src/automaton/build.rs`, which is runtime code).
- A new check after the band requires that file to hold exactly one `Command::new("git")` (the `git` helper, which takes its arguments only as a parameter) and no literal `.arg(` / `.args([` call, so git cannot be run there any other way.
- The same check extracts every `git(&[ ... ])` call, collapses whitespace, and accepts only the three read-only forms: `"rev-parse", "--short=12", "HEAD"`, `"symbolic-ref", "-q", "HEAD"` and `"rev-parse", "--git-path", <variable>`. This matters because `symbolic-ref` with a second argument would rewrite HEAD, so a subcommand-only pin is not enough.

## Changes

- `scripts/check_invariants.sh`: add the path to the §1 git allowlist regex and a bullet to the permitted-locations comment above it; add the build-script check described above, modelled on the existing `changes/mod.rs` subcommand check, reporting under §1.
- `crates/surface/aura-app/build.rs`: a doc-comment line on `git` saying it is read-only, a declared §1 exception, and pinned by `scripts/check_invariants.sh`, so whoever edits it next knows. No behaviour change.
- `docs/invariants.md`: a row in the "Subprocess surfaces" table and a row in the table of operations that intentionally do not route through the kernel, giving the reason (build time, unreachable by agents, read-only, the three exact calls, `AURA_GIT_SHA` override) and naming the pinning check.
- `changelog.d/invariants-script-fails-on-aura-app-buil-rus296.md`: a short `Fixed` entry saying the invariants check passes again and the build-time commit stamp is a declared, pinned exception.

## Verification

Run from `repos/aura-harness`:

- `bash scripts/check_invariants.sh` passes.
- Temporarily change a call in `build.rs` (for example to `"symbolic-ref", "HEAD", "refs/heads/x"`, then a literal `.arg("push")`) and confirm the check fails, then revert.
- `cargo fmt --all -- --check`, `cargo clippy -p aura-app --all-targets -- -D warnings` and `cargo test -p aura-app` (the only crate touched, by a comment), plus `bash scripts/check_file_size.sh`.

Then `git_ship` and a short report to COO2.
