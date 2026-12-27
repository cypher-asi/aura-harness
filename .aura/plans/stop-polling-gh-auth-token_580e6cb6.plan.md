---
name: Stop polling gh auth token
overview: The merge queue asks `gh auth token` before every remote git command; keep the token in memory and ask `gh` again only when it is old, missing or refused.
created_at: 2026-12-20T04:00:00Z
author: 24e0968a10ac96534bd16eb5ba8e009d83d38f9b525ab05fb320e8428eb7c44b
model: claude/claude-fable-5-2
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-3
todos:
- id: cache
  content: Cache the gh token in GhForge with refresh on age, absence and refusal
  status: pending
- id: refusal
  content: Report git sign-in failures to the credentials from lease.rs and integrate/remote.rs
  status: pending
- id: tests
  content: Tests, docs, changelog, fmt, clippy, ship
  status: pending
---

# Stop polling gh auth token

The merge queue asks `gh auth token` before every remote git command; keep the token in memory and ask `gh` again only when it is old, missing or refused.

## Todos

- [ ] Cache the gh token in GhForge with refresh on age, absence and refusal
- [ ] Report git sign-in failures to the credentials from lease.rs and integrate/remote.rs
- [ ] Tests, docs, changelog, fmt, clippy, ship

<!-- end of generated header: edit below -->

## What calls it

`GhForge::git_token` in `crates/exec/aura-exec-merge-queue/src/forge/gh/token.rs` runs `gh auth token --hostname github.com` on every call. `Login::of` calls it before every remote git command of the merge queue (`lease.rs` and `integrate/remote.rs`: each `ls-remote`, fetch and push, the lease's renewals and `holds()` checks, the processor's 15 s poll), for every open repo. That adds up to a spawn every couple of seconds while idle. The Integrations panel's `gh auth token` (`aura-engine-integrations`) runs only on a refresh the user causes, so it stays.

## The change

- `forge/gh/token.rs` keeps the token `gh` printed with the time it was read. A token younger than 5 minutes is returned without running `gh`. A "no token" answer is kept for 30 seconds, so a signed-out `gh` isn't asked on every git call either, and a new `gh auth login` is seen within 30 seconds.
- Tokens that need no process (fixed, the Integrations panel's, `GH_TOKEN`, `GITHUB_TOKEN`) are still read on each call and are never cached.
- `GitCredentials` gets `token_refused(&GitToken)` (default: nothing). `GhForge` marks its kept token stale when it is the refused one, so the next call asks `gh` again. The last token stays as the fallback when `gh` doesn't answer, as now.
- `credentials.rs` gets one helper that runs a remote git command with the login and reports a refusal when git fails with a sign-in error (authentication failed, could not read Username/Password, HTTP 401/403). The four call sites in `lease.rs` and `integrate/remote.rs` use it.

## Decisions

- Interval: 5 minutes for a token, 30 seconds for none. `gh` OAuth tokens don't expire on a clock, so refusal is what forces a refresh; the interval only bounds how long a replaced token is used unnoticed.
- The cache is per `GhForge` (shared by its clones), so `gh` runs at most once per 5 minutes per open repo.

## Tests

Unit tests in `forge/gh/token/tests.rs` with a fake `gh` that counts its runs: many calls run it once; a refused token is read again and the new login's token returned; a stale one is read again after the interval (the age is set by the test, no sleeps); no token is asked again only after the short interval. A test in `credentials.rs` for which git failures count as a refusal.

## Other busy loops

List in the report what I find in the idle path and fix only what is small.
