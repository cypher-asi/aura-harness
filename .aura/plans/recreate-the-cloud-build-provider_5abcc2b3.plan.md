---
name: Recreate the cloud build provider
overview: Prove the sandboxed provider build works end to end on a boxd machine (this one), fix whatever stops a full aura build in the jail through the merge queue, and replace the old provider machine with a fresh one made by a hub on current main.
created_at: 2026-12-11T03:25:54Z
author: a47c0a8da46b98aa89418b5c6dc430133edc91e692f7c4daf2e97a7b56c67f9f
model: claude/claude-opus-5-5
machine: aura-rus840-a47c
todos:
- id: tests
  content: Run the ignored sandbox tests on this boxd machine
  status: pending
- id: fullbuild
  content: Add and run an ignored full-aura-build test through Publisher::provider in the systemd jail; time it
  status: pending
- id: fix
  content: Fix whatever stops the full build in the sandbox, with a test, through the merge queue
  status: pending
- id: cleanup
  content: Remove the aura-build user and jail folders from this machine
  status: pending
- id: replace
  content: Replace the old provider machine with a fresh one from a hub on current main (needs the hub's boxd key)
  status: pending
---

# Recreate the cloud build provider

Prove the sandboxed provider build works end to end on a boxd machine (this one), fix whatever stops a full aura build in the jail through the merge queue, and replace the old provider machine with a fresh one made by a hub on current main.

## Todos

- [ ] Run the ignored sandbox tests on this boxd machine
- [ ] Add and run an ignored full-aura-build test through Publisher::provider in the systemd jail; time it
- [ ] Fix whatever stops the full build in the sandbox, with a test, through the merge queue
- [ ] Remove the aura-build user and jail folders from this machine
- [ ] Replace the old provider machine with a fresh one from a hub on current main (needs the hub's boxd key)

<!-- end of generated header: edit below -->

## What this machine can and cannot do

This member machine is a boxd VM with systemd and passwordless sudo, the same base the provider boots from, so the jail (`build_cache/jail.rs`) runs here exactly as on the provider. It holds no boxd API key and no GitHub App key: the provider machine is made, claimed and given its read-only token (`AURA_GHR_<install>_<repo>`) only by a hub (`CloudHub::start_own_build_provider`, called once per app run by `aura-app`'s `factory/runner/provider.rs`). Destroying the old machine and making the new one therefore needs the hub's boxd key, which only the user (or the hub) has.

## Steps

- Run the two ignored sandbox tests here: `cargo test -p aura-engine-cloud --lib -- --ignored the_systemd_jail`.
- Add an ignored test, `the_systemd_jail_builds_aura`, that runs the real `Publisher::provider` with `Jail::system()` over a clone of this repository's main and checks a published, attested record whose binary answers `--help`. Run it here and time it. It is the repeatable form of "a full build in the sandbox", runnable on the new provider too.
- If the build fails or stalls in the sandbox, find the cause from `build.log` and the unit's journal, fix it with a test, and ship through the merge queue.
- Clean this machine afterwards: remove the `aura-build` user and `/var/lib/aura-build`, so nothing extra is left here.
- Replacement of the machine: the old provider (`aura-builds-<install>-<tag>`) is destroyed (not hibernated, so its disk goes), and the hub, running a build of current main, starts a new one from the base snapshot; it gets only the read-only secret. Without a boxd key here this is the user's step, stated exactly in the report.

## Decisions

- The provider's disk is not reused: destroy, not stop, so the next `ensure_provider` makes a new machine.
- The full-build proof runs first on this machine, because it is the step that never finished and needs no credential.
