---
name: 'Cloud unsaved-work check: no false unpushed commits'
overview: Make the unsaved-work inspection of a cloud machine compare against what the machine was seeded with, so a fresh managed member reports no unpushed commits, while a workspace with no baseline at all reads as not checked.
created_at: 2026-12-20T03:59:48Z
author: 12e10c36cf5c89e598cee6382d25692460e1f9ee95fda6ef7492510539f9173b
model: claude/claude-fable-5-2
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-4
todos:
- id: node-inspect
  content: Node inspect excludes refs/aura/hub-head and fails without any baseline
  status: pending
- id: hub-probe
  content: Shell probe excludes refs/aura/hub-head
  status: pending
- id: tests
  content: Tests for seeded-clean, real unpushed, no-baseline
  status: pending
- id: ship
  content: fmt, clippy, tests, changelog, ship
  status: pending
---

# Cloud unsaved-work check: no false unpushed commits

Make the unsaved-work inspection of a cloud machine compare against what the machine was seeded with, so a fresh managed member reports no unpushed commits, while a workspace with no baseline at all reads as not checked.

## Todos

- [ ] Node inspect excludes refs/aura/hub-head and fails without any baseline
- [ ] Shell probe excludes refs/aura/hub-head
- [ ] Tests for seeded-clean, real unpushed, no-baseline
- [ ] fmt, clippy, tests, changelog, ship

<!-- end of generated header: edit below -->

## Cause

A managed machine's checkout is built by the node from a bundle (`seed/checkout.rs`): `git init`, `bundle unbundle`, checkout. It has no `origin` and no `refs/remotes/*`. The node's inspection (`work_recovery.rs`, `inspect`) runs `git log --oneline -50 HEAD --branches --not --remotes`. With no remote-tracking refs, `--remotes` excludes nothing, so the newest 50 commits of the whole history are listed. Reproduced on my own machine `aura-vm-…-4`: `git for-each-ref` shows only `refs/aura/base`, `refs/aura/hub-head` and my branch, all at 77d1886b3.

## Fix

The seed records the commit it was given as `refs/aura/hub-head` ("what the hub has of the agent's branch"). Everything reachable from it came from the hub, so destroying the machine loses none of it.

- In `repos/aura-harness/crates/surface/aura-node/src/gateway/handlers/cloud/work_recovery.rs`, `inspect` first lists the baseline refs (`refs/remotes` and `refs/aura/hub-head`). With none, it fails with the existing "workspace could not be inspected" error, so the hub reports not checked rather than a meaningless list or a clean machine. Otherwise the log excludes `--remotes` and `refs/aura/hub-head` when present.
- In `repos/aura-harness/crates/engine/aura-engine-cloud/src/hub/unsaved.rs`, the shell probe for unmanaged machines excludes the same ref, tolerating its absence.

The check never gets more lenient about commits made on the machine: they are not reachable from the seed ref.

## Tests

- Node: a seeded checkout (no remote, `hub-head` at the seed) inspects clean; a commit on top is listed alone; uncommitted files still listed; a checkout with neither remote refs nor `hub-head` returns 409.
- Hub: the probe command names the seed ref.

## Rollout

The main fix runs on the VM's node, so it takes effect once main CI's cloud-publish has published the new node image.
