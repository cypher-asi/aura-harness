---
name: 'P8: the merge queue is cloud-only'
overview: 'For a repo with a cloud runner, nothing automatic ever lands on the laptop again: the supervisor replaces a broken runner with a fresh machine instead of handing the queue back, the link has no fallback, and the app starts no processor while the runner owns the queue. Repos without GitHub or a boxd key keep the local queue unchanged. The user''s explicit switch to local (cloud-outages.md) stays as a mode.'
created_at: 2026-12-10T22:45:37Z
author: 7d8b5774a288ae98ba188fe6fff4fdfc4b301ca7da80427fa07309485e4121b6
model: claude/claude-opus-5-5
machine: aura-rus835-7d8b
todos:
- id: lib-link
  content: 'aura-exec-merge-queue: remove link fallback (FALLBACK_MISSES, without_fallback), rename LinkState::Fallback to HandingBack, update tests (unreachable stays waiting; explicit take_local lands; notices from fixture page)'
  status: pending
- id: cloud-replace
  content: 'aura-engine-cloud: CloudHub::replace_queue_runner (destroy, wait gone, start); rename RunnerState::Fallback; tests with fake provider'
  status: pending
- id: app-supervisor
  content: 'aura-app supervisor: Action::Replace instead of HandBack, REPLACE_EVERY, lease-evidence rule; drop hand-back code; old ladder migration; tests'
  status: pending
- id: app-processor
  content: 'aura-app service: processor only for repos that land here; one-shot start on gate open; tests'
  status: pending
- id: docs
  content: 'Docs: aura-in-the-cloud.md P8 as built + decisions, merge-queue-runner.md §4/§6, roadmap 2.3/2.4 status, cloud-outages.md; changelog.d entry'
  status: pending
- id: ship
  content: fmt, clippy, tests for touched crates, file-size check; merge main; git_ship
  status: pending
---

# P8: the merge queue is cloud-only

For a repo with a cloud runner, nothing automatic ever lands on the laptop again: the supervisor replaces a broken runner with a fresh machine instead of handing the queue back, the link has no fallback, and the app starts no processor while the runner owns the queue. Repos without GitHub or a boxd key keep the local queue unchanged. The user's explicit switch to local (cloud-outages.md) stays as a mode.

## Todos

- [ ] aura-exec-merge-queue: remove link fallback (FALLBACK_MISSES, without_fallback), rename LinkState::Fallback to HandingBack, update tests (unreachable stays waiting; explicit take_local lands; notices from fixture page)
- [ ] aura-engine-cloud: CloudHub::replace_queue_runner (destroy, wait gone, start); rename RunnerState::Fallback; tests with fake provider
- [ ] aura-app supervisor: Action::Replace instead of HandBack, REPLACE_EVERY, lease-evidence rule; drop hand-back code; old ladder migration; tests
- [ ] aura-app service: processor only for repos that land here; one-shot start on gate open; tests
- [ ] Docs: aura-in-the-cloud.md P8 as built + decisions, merge-queue-runner.md §4/§6, roadmap 2.3/2.4 status, cloud-outages.md; changelog.d entry
- [ ] fmt, clippy, tests for touched crates, file-size check; merge main; git_ship

<!-- end of generated header: edit below -->

## What changes

**Never hand back automatically.** The supervisor's ladder (`aura-app` `factory/runner/supervisor.rs`) recycles the runner twice, as it does now. Its last step is `Action::Replace`: the runner's machine is destroyed and a fresh one is made (`CloudHub::replace_queue_runner`), at most once every `REPLACE_EVERY` (1 h). Merges wait for the runner in between. `Action::HandBack`, `CLOUD_AGAIN_AFTER`, the ladder's `handed_back_at`/`handed_back_why`, `may_return`, `keep_hand_back`, `runner_kept_lease` and `HANDED_BACK` are removed. A ladder file saved by an older build that says "handed back" still reads, the old fields are ignored, and the queue goes back to the runner.

**Replace only when the lease shows the runner stopped.** A replacement destroys a disk, so it needs positive evidence: the lease read from GitHub is expired or missing. A runner the hub just can't reach (because the laptop is offline, say) is never replaced on silence alone.

**The link has no fallback** (`aura-exec-merge-queue` `runner/link.rs`). `FALLBACK_MISSES`, `without_fallback` and the `fallback` flag are removed. A missed poll always answers `Unreachable { misses }` and never opens the gate. `LinkState::Fallback` becomes `LinkState::HandingBack`: that state only occurs while the hub hands the lease back after the user's explicit local mode. `RunnerState::Fallback` (engine-cloud) is renamed to match.

**No processor while the runner owns the queue** (`factory/service.rs`). The watcher and feed start for every repo. The processor starts only for a repo that lands here: one with no runner hook (no GitHub, no boxd key, or the runner turned off), or one in the user's local mode. A runner hook gets a one-shot "start the local processor" handle, which runs the first time the gate opens (the user's Stop, `/local`, a saved local choice).

## Decisions (the doc's P8 section gets them)

- *The user's explicit local mode stays.* `/local`, `/cloud stop-runner` and the runner's Stop still move landing to this computer, behind the lease. They are the cloud-outage escape hatch, and the user chooses them. This is the "local landing is a mode" of roadmap §2.4.
- *Because that mode stays, the node's `/v1/queue/handoff`, `/release` and `/release-if-drained` stay.* The explicit switch back to cloud needs the handoff, or else the runner's branch intake would queue again heads the hub had cancelled or failed. Nothing automatic calls these routes now.
- *The takeover gate stays, as that mode's fence.* Nothing automatic opens it any more.
- *The read-only view is the mirrored queue file for now.* The app's `MergeQueue` stays as the store that the QUEUE tab, notices and overlap warnings read, with no processor on it. A page-only view that deletes `state/mirror.rs` and related files is a follow-up (P8b).
- *Replace means destroy and make again under the same name.* The lease owner is `runner:<name>`, so the fresh runner takes its own lease back at once. Queued work comes back through the branch intake and the hub's resend.

## Tests

- The supervisor never hands back: recycle, recycle, replace, then wait until `REPLACE_EVERY`. No replace without a lease read, or while a lease is live. An old ladder that says handed back reads and climbs again.
- The engine-cloud fake provider: a replaced runner's machine is destroyed and a fresh one is created with the same name.
- The library: an unreachable runner's link stays `Unreachable` for many polls, the hub never takes the runner's expired lease, and its queued entry stays queued. Only the user's `take_local` lets the hub land. A runner that comes back still gets the queue handed back.
- Service: a view-only repo starts no processor, and the first open of the gate starts one only once. A repo with no runner starts its processor at once and lands as before.
- Notices from a fixture page: a runner page with a merged entry announces `Finished` on the hub's queue.
