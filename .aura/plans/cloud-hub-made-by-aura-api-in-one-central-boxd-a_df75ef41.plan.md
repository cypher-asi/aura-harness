---
name: Cloud hub made by aura-api in one central boxd account
overview: aura-api gets a route that makes the caller's cloud hub in the central boxd account with its own BOXD_API_KEY, driven step by step by the desktop's polls. The coordinator's switch and `aura cloud activate` call it with the user's zauth token, with no prompt and no boxd key on the computer.
created_at: 2026-12-12T20:21:23Z
author: 411a7262c9b171c83d0037bac3cfeb583a31ab6f14c9110974006bb96ff75bc4
model: claude/claude-opus-5-5
machine: aura-rus891-411a
todos:
- id: shared
  content: aura-db code 56; aura-api cloud_hubs boxd trait/types, config, wire; aura-hub-client DeviceApi methods
  status: pending
  phase: 'Phase 1: aura-api'
- id: grpc
  content: aura-api tonic boxd client implementing the trait
  status: pending
  phase: 'Phase 1: aura-api'
- id: machine
  content: aura-api state machine, store, routes, rate limit, cleanup, tests
  status: pending
  phase: 'Phase 1: aura-api'
- id: ship1
  content: README, changelogs, fmt/clippy/test; ship phase 1
  status: pending
  phase: 'Phase 1: aura-api'
- id: harness
  content: aura hub cloud-setup; desktop switch via aura-api; aura cloud activate via aura-api; tests
  status: pending
  phase: 'Phase 2: desktop'
- id: docs
  content: aura-in-the-cloud.md, cloud-isolation.md, hub-build workflow, changelog; ship phase 2
  status: pending
  phase: 'Phase 2: desktop'
- id: live
  content: Live run with a disposable hub, then delete it
  status: pending
  phase: 'Phase 3: live'
---

# Cloud hub made by aura-api in one central boxd account

aura-api gets a route that makes the caller's cloud hub in the central boxd account with its own BOXD_API_KEY, driven step by step by the desktop's polls. The coordinator's switch and `aura cloud activate` call it with the user's zauth token, with no prompt and no boxd key on the computer.

## Todos

- [ ] aura-db code 56; aura-api cloud_hubs boxd trait/types, config, wire; aura-hub-client DeviceApi methods
- [ ] aura-api tonic boxd client implementing the trait
- [ ] aura-api state machine, store, routes, rate limit, cleanup, tests
- [ ] README, changelogs, fmt/clippy/test; ship phase 1
- [ ] aura hub cloud-setup; desktop switch via aura-api; aura cloud activate via aura-api; tests
- [ ] aura-in-the-cloud.md, cloud-isolation.md, hub-build workflow, changelog; ship phase 2
- [ ] Live run with a disposable hub, then delete it

<!-- end of generated header: edit below -->

## Findings

- RUS880's branch holds only an old plan file. RUS889 built nothing. What is on main (q1603) makes the hub on the desktop with the desktop's own `BOXD_API_KEY`, behind an offer you confirm by flipping a second time. That is replaced.
- aura-api is Rust on Vercel (60 s per request), in its own workspace that doesn't depend on any harness crate. boxd's API is gRPC, so aura-api needs a small boxd client of its own (tonic, with protox compiling the vendored `api.proto` by path).
- Agents can't install workflow files (I8). A CI job that publishes the hub's build has to go through `.github/ci-workflows/` and `scripts/install-ci-workflows.sh`, which the user runs.

## aura-api: `/v1/hub/cloud`

- `POST /v1/hub/cloud` (zauth bearer, sign-in under 10 minutes old) makes the caller's hub or carries on making it, then returns `{"cloud_hub":{state, step, machine, hub_id, reason}}`. The desktop polls it until `state` is `ready` or `failed`. `GET /v1/hub/cloud` only reads the status. `DELETE /v1/hub/cloud` destroys the hub and cleans up after it.
- Vercel can't do work after it has answered, so each call runs steps for about 40 s and then saves where it stopped. Each step is safe to run again. A lease in the row stops two calls from running steps at the same time.
- The steps:
  1. Find or create the machine `aura-hub-<user uuid>`: private, isolated, labelled `aura.role=hub` and `aura.user=<uuid>`.
  2. Wait until it runs, and check boxd's view of it (isolated, not shared, labelled).
  3. Start a detached setup job (`systemd-run`) that downloads the hub build, checks its sha256 and installs it, then runs `aura hub cloud-setup unit`.
  4. Poll that job.
  5. Check the hub with `aura hub cloud-setup check` plus GetVm.
  6. In one call: mint the `org`-kind key `aura-hub-<uuid>` (90 days), check the fence with that key (GetVm, ListVms and Exec must all be refused), then hand the key and the machine name over on Exec stdin. The key's secret is never stored.
  7. Register the `hubs` row, run `aura hub key` as `aura-hub`, write the grant, and run `aura hub granted`.
  8. Restart the hub.
- One hub per user, enforced three ways: a single row per user (new keyed_rows table 56 `cloud_hub_makes`), a machine name derived from the user, and a lookup by label before anything is created.
- New creations are rate-limited per user (3 a day). A live cloud hub is returned as it is.
- A permanent failure (refused, fence breached, failed checks or job, or past the 20-minute deadline) cleans up: it destroys the machine, deletes the minted keys, retires the row it registered and revokes the grant. A transient boxd error is retried on later polls.
- Environment: `BOXD_API_KEY` (required; without it the route answers 503 `CLOUD_HUBS_UNAVAILABLE`), plus optional `BOXD_ORG`, `BOXD_BASE_URL`, `AURA_HUB_BUILD_URL` and `AURA_HUB_BUILD_SHA256`. By default the build comes from the repo's public GitHub release `hub-build`, with its `aura.sha256` next to it.
- Tests use a fake boxd: auth is required, one hub per user (calls repeated by the same user and by two users), cleanup on failure (fence breach, failed checks, deadline), the rate limit, the lease, and DELETE.

## Harness

- `aura hub cloud-setup unit|check|key-file|machine-file`: the hub's own build runs aura-engine-cloud's scripts, so they stay in one place and aura-api only calls them.
- `aura-hub-client` `DeviceApi`: `make_cloud_hub`, `cloud_hub` and `destroy_cloud_hub`.
- `aura-app` `hub_switch`: the offer, the survey, `ShownConfirm` and `DeviceBoxd` are gone. A coordinator's flip to the cloud checks `GET /v1/hub`. If a hub runs, the coordinator moves. If none does, the coordinator moves and a "Making your cloud hub" console polls aura-api, one line per step. Flipping back brings the coordinator home.
- `aura cloud activate` runs the same polled call. `--yes` stays for scripts. The device-key flags are removed.
- Tests: a flip to the cloud with no hub makes it through a fake aura-api and moves; with a hub it only moves; a flip back comes home; an aura-api refusal is reported; signing out refuses. The `hub_fence` tests stay.

## Docs, CI, live run

- `docs/aura-in-the-cloud.md`: Activation, P6a "The switch" and C17 (superseded). `docs/cloud-isolation.md`: the single org as a known limit next to the warning (I10, an org per user or label-scoped keys). Plus the aura-api README.
- `.github/ci-workflows/hub-build.yml` publishes the cloud build and its sha256 to the `hub-build` release. The user installs it with `scripts/install-ci-workflows.sh`.
- Changelogs for aura-api, aura-db and aura-harness.
- Ship in phases: aura-api and aura-db first, then the harness. After the deploy, try it live with a disposable hub and delete it.

## Decisions

- The hub's build is chosen by aura-api, never by the caller. A build the user sent could read the central org's `org`-kind key off their hub, and that key reaches other users' shared machines.
- The coordinator still moves through the desktop's existing placement. That placement already uses the local key, just as spawning members does. Making the hub no longer needs that key. Carrying the channel itself to the cloud hub is still P9.
- The hub is made whether or not the coordinator's move worked.
