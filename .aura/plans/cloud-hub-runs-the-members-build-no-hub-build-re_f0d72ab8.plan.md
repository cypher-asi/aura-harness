---
name: Cloud hub runs the members' build, no hub-build release
overview: The cloud hub gets the same cloud build the desktop gives its members, named by the desktop when it asks aura-api for the hub and fetched by the hub's machine from the build provider or runner cache, so the hub-build release, its workflow and the 503 "build isn't published" go away. Flipping the last coordinator back home puts the cloud hub to sleep, and the next flip to the cloud wakes it on the desktop's current build.
created_at: 2026-12-13T01:42:27Z
author: 3363063f0ca275c663265464762735aa815bcc732d3f8a862dbbb9f3d4095a7a
model: claude/claude-opus-5-5
machine: aura-rus906-3363
todos:
- id: client-type
  content: Add CloudBuildSource, make body, sleep call and asleep to aura-hub-client
  status: pending
  phase: 'Phase 1: Shared type'
- id: api-build
  content: 'aura-api: drop HubBuild/release, take the named build, validate holder and shared-org guard'
  status: pending
  phase: 'Phase 2: aura-api'
- id: api-setup-job
  content: 'aura-api: setup job fetches from the holder with capability on stdin, skips same sha'
  status: pending
  phase: 'Phase 2: aura-api'
- id: api-sleep
  content: 'aura-api: Boxd::hibernate, POST /v1/hub/cloud/sleep, wake from Running'
  status: pending
  phase: 'Phase 2: aura-api'
- id: api-tests
  content: 'aura-api: update and add tests, split steps.rs under 500 lines'
  status: pending
  phase: 'Phase 2: aura-api'
- id: engine-source
  content: 'aura-engine-cloud: CloudHub::hub_build_source from sidecar, pushed or push'
  status: pending
  phase: 'Phase 3: Desktop'
- id: app-switch
  content: 'aura-app: send the build on every flip, sleep on last flip home, new error texts, tests'
  status: pending
  phase: 'Phase 3: Desktop'
- id: cli-activate
  content: 'aura-cli: cloud activate sends the sidecar build'
  status: pending
  phase: 'Phase 3: Desktop'
- id: docs
  content: Delete hub-build.yml; update cloud docs, isolation doc, aura-api README, .env.example, changelogs
  status: pending
  phase: 'Phase 4: Docs'
- id: checks-ship
  content: fmt, clippy, focused tests, file-size check; git_ship
  status: pending
  phase: 'Phase 5: Land and verify'
- id: live-check
  content: Post needs_user for the live flip to cloud and back; report
  status: pending
  phase: 'Phase 5: Land and verify'
---

# Cloud hub runs the members' build, no hub-build release

The cloud hub gets the same cloud build the desktop gives its members, named by the desktop when it asks aura-api for the hub and fetched by the hub's machine from the build provider or runner cache, so the hub-build release, its workflow and the 503 "build isn't published" go away. Flipping the last coordinator back home puts the cloud hub to sleep, and the next flip to the cloud wakes it on the desktop's current build.

## Todos

- [ ] Add CloudBuildSource, make body, sleep call and asleep to aura-hub-client
- [ ] aura-api: drop HubBuild/release, take the named build, validate holder and shared-org guard
- [ ] aura-api: setup job fetches from the holder with capability on stdin, skips same sha
- [ ] aura-api: Boxd::hibernate, POST /v1/hub/cloud/sleep, wake from Running
- [ ] aura-api: update and add tests, split steps.rs under 500 lines
- [ ] aura-engine-cloud: CloudHub::hub_build_source from sidecar, pushed or push
- [ ] aura-app: send the build on every flip, sleep on last flip home, new error texts, tests
- [ ] aura-cli: cloud activate sends the sidecar build
- [ ] Delete hub-build.yml; update cloud docs, isolation doc, aura-api README, .env.example, changelogs
- [ ] fmt, clippy, focused tests, file-size check; git_ship
- [ ] Post needs_user for the live flip to cloud and back; report

<!-- end of generated header: edit below -->

## Why the hub was a separate build

When hub creation moved to aura-api in Aura's one central boxd account (C17), aura-api stopped trusting any build a desktop named. The hub's `org`-kind key reaches every shared machine in that one org, and that includes other users' members, runners and providers. So `docs/cloud-isolation.md` §4 says the only thing keeping that key safe is that "the hub runs a build aura-api chose, never one the user picked". aura-api runs on Vercel, has no desktop and can't reach a build provider, so the only build source it could name was a GitHub release (`AURA_HUB_BUILD_URL`, default `releases/download/hub-build/aura`). That release could only be filled by `.github/ci-workflows/hub-build.yml`, and that workflow was never installed, because agents' tokens can't write workflows. Nothing about the program itself needs a different build. The hub already runs `aura hub serve --cloud` from the same `aura` binary as the members, and the members' provider builds are already the no-`local-shell` kind a cloud hub requires (C25).

## The new shape

The hub gets its build exactly as a member does. The desktop names the cloud build it gives its machines: the `CachedBuild` record with build id, sha256, commit, holder machine and capability. That record comes from the adopted sidecar (`aura.cache.json`) or from the build the fleet pushed once. The hub's machine then fetches `GET /v1/builds/<id>/packed` from that holder (BLD1 or MRU1), checks the sha256, runs `--help`, installs it, and runs `aura hub cloud-setup unit` as before. There is no release, no workflow and no publish step.

The cross-user risk is the one real difference left, and the plan keeps it small instead of keeping a separate build:

- aura-api accepts a named build only from a holder it can see in the central org, shared, and labelled `aura.role=build-provider` or `aura.role=queue-runner`. It reads the holder's domain itself with `GetVm`, so the desktop never supplies a URL.
- aura-api refuses to make or refresh a hub from a user's build while boxd lists another user's hub (`aura.role=hub` with a different `aura.user`) in the org. The answer is 409 `CLOUD_ORG_SHARED`, naming the machine. This enforces the existing rule that a second user waits for an org per user or for label-scoped keys (I10). Either of those confines a hub's key to its own user's machines, and then running the user's own build is harmless.
- The hub follows the build of the desktop that last flipped. That is the "same build as the desktop" the user asked for, and it is recorded as a choice.

```mermaid
sequenceDiagram
  participant D as Desktop
  participant A as aura-api
  participant H as HUB1
  participant B as BLD1 or MRU1
  D->>D: coordinator moves to the cloud (gets the cloud build as members do)
  D->>A: POST /v1/hub/cloud {build, sha256, commit, holder, capability}
  A->>A: GetVm(holder): in org, shared, build holder; no other user's hub
  A->>H: Exec setup job (capability on stdin)
  H->>B: GET /v1/builds/<id>/packed
  H->>H: sha256, --help, install, cloud-setup unit
  D->>A: flip back (last cloud coordinator): POST /v1/hub/cloud/sleep
  A->>H: HibernateVm
```

## aura-api changes (`repos/aura-api`)

- In `crates/aura-hub-client/src/device.rs`, add a serde type `CloudBuildSource { build, sha256, commit, holder, capability }`. Change `make_cloud_hub(zid, &CloudBuildSource)` to send it as the JSON body, add `sleep_cloud_hub(zid)`, and add `asleep: bool` (serde default) to `CloudHubView`. aura-api already depends on this crate, so both sides share the type.
- In `config/cloud_hubs.rs`, remove `HubBuild`, `DEFAULT_HUB_BUILD_URL`, `AURA_HUB_BUILD_URL` and `AURA_HUB_BUILD_SHA256`, and remove the `build` field from `CloudHubConfig` and `CloudHubs`. Delete `fetch_sha256` and `build_sha256` from `cloud_hubs/run.rs` and `steps.rs`.
- In `routes/cloud_hub.rs`, `POST /v1/hub/cloud` requires the body. A missing body answers 400 `HUB_BUILD_REQUIRED` ("update Aura"), and values that aren't plain answer 400 too: 16-hex build id, 64-hex sha256 and capability, and a holder name in boxd's charset. Replace `NoBuild` / 503 `HUB_BUILD_UNAVAILABLE` with 422 `HUB_BUILD_REFUSED` (the holder is missing, not shared or not a build holder) and 409 `CLOUD_ORG_SHARED`. Both are checked before a new attempt is counted. Add `POST /v1/hub/cloud/sleep`, which needs a fresh sign-in.
- In `cloud_hubs/run.rs`, `make(owner, build)` validates the holder and the shared-org guard before a new attempt and before a build refresh. `refresh` compares the caller's sha256 instead of a published one. A `Ready` hub marked `asleep` starts a refresh from `Step::Running`, which wakes the machine, and then continues through the normal steps. Add `sleep(owner)`: when the hub is `Ready` and not mid-refresh, it calls `hibernate` and sets `asleep`; otherwise it returns the view unchanged.
- In `cloud_hubs/making.rs`, add the fields `build: Option<String>`, `holder: Option<String>` and `asleep: bool`, all with serde defaults so old rows still read. `refresh_from(caller_sha256, now)` replaces the published sha256, and the view carries `asleep`. The capability is never stored: each poll carries it.
- In `cloud_hubs/scripts.rs`, `setup_job(holder_url, build, sha256)` first writes the capability from `Exec` stdin to a root-only `0600` file in `/var/lib/aura-hub-setup`. The detached job then skips the download when `/usr/local/bin/aura` already has that sha256. Otherwise it runs `curl -H @file .../v1/builds/<id>/packed`, gunzips, checks the sha256, runs `--help`, installs, and runs `aura hub cloud-setup unit`. It always removes the capability file.
- In `cloud_hubs/boxd.rs`, `grpc/calls.rs` and `fake.rs`, add `Boxd::hibernate` (boxd's `HibernateVm`). The fake models the hibernated state and the hub labels the guard reads.
- `steps.rs` is at 421 lines, so move the build steps into a `cloud_hubs/build_step.rs` (or a `steps/` folder) to stay under the 500-line limit.
- Update the tests in `cloud_hubs/tests.rs`, `refresh_tests.rs` and `tests/it/cloud_hub/mod.rs`. They should show that a hub is made from a named build with no release, that a missing body gets 400, that a holder that isn't a build holder gets 422 with no attempt counted, that another user's hub gets 409, that a new sha256 refreshes from `Build`, that sleep hibernates, and that the next make wakes from `Running`. The test for `setup_job` should show the capability never appears in the command and that unplain values are refused.

## Desktop changes (`repos/aura-harness`)

- In `aura-engine-cloud`, add `CloudHub::hub_build_source() -> Result<CachedBuild, String>`. It returns the record members fetch for the current cloud build (`hub_build()` digest): the sidecar when its build matches, otherwise `fleet.pushed_build(digest)`, otherwise one `push_build` as a placement would do it. When none of those works it returns an error naming why (for example "machines got it by upload"). The logic lives in `fleet/build_fetch.rs` and `fleet/build_push.rs`, exposed through `hub/`.
- In `aura-app` `hub_switch`, the `CloudHubs` trait gets `make_step(&CloudBuildSource)` and `sleep()`. `HubSwitch::make(build, on_line)` is given the build. In `fresh.rs`, `explain` drops `HUB_BUILD_UNAVAILABLE` and explains `HUB_BUILD_REQUIRED`, `HUB_BUILD_REFUSED` and `CLOUD_ORG_SHARED`.
- In `event_loop/cloud/hub_switch.rs` and `placement.rs`:
  - Every coordinator flip to the cloud, once the move has ended, runs the visible console. It reads `hub_build_source()` from the connected `CloudHub` and calls `make`. A running hub with the same build answers ready at once, and a sleeping one shows its wake steps. The quiet `refresh_after_move` goes away.
  - A coordinator flip to local, when no other coordinator of this desktop's hub is still placed in the cloud, spawns `switch.sleep()` and says in the chat that the cloud hub sleeps until a coordinator moves to the cloud again.
  - Update `event_loop/tests/hub_switch_flips.rs` and `hub_switch/tests.rs` to match.
- In `aura-cli` `cloud_commands/activate.rs`, `aura cloud activate` reads the sidecar of `cloud_binary_path(AURA_HOME)` and sends it. Without a sidecar it stops with "start Aura with cloud on, or flip a coordinator to the cloud, so it adopts a cloud build".
- Runner GitHub auth is not touched, so RUS902's single-github-app work is unaffected and needs no coordination.

## Removed, kept and documented

- Delete `.github/ci-workflows/hub-build.yml`. It was never installed into `.github/workflows/`.
- Keep `scripts/install-ci-workflows.sh`. It still installs the other CI workflows (`native-ios.yml` in `ci-workflows/` differs from the installed copy), which is unrelated to hubs. The root `README.md` mention is about those workflows and stays accurate.
- `repos/aura-harness/docs/aura-in-the-cloud.md`:
  - §3: the hub's own build is the desktop's cloud build.
  - §4 Activation step 3.
  - P6a "The switch": a new "Why the hub was a separate build" note, the new build choice, the sleep and wake behaviour, and the removal of "A build that isn't published makes nothing".
  - New decision C32 in §12.
  - §13: drop the hub-build.yml install and the two variables.
- `repos/aura-harness/docs/cloud-isolation.md` §4: the known limit now rests on the one-user-per-org guard instead of "a build aura-api chose".
- `repos/aura-api/README.md` ("Cloud hubs" and the variables table) and `repos/aura-api/.env.example`.
- Changelog entries go in `repos/aura-api/changelog.d/` and `repos/aura-harness/changelog.d/`, named after the branch.

## Checks and the live run

Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test -p aura-api -p aura-hub-client` in `repos/aura-api`. In `repos/aura-harness`, run clippy plus `cargo test -p aura-engine-cloud -p aura-app -p aura-cli` (focused on hub_switch, build_fetch and activate), and `bash repos/aura-harness/scripts/check_file_size.sh`. Then ship through the merge queue.

This machine has no zID session or boxd key. After landing, once Vercel has deployed aura-api from main, the live check needs the user's desktop rebuilt from main: flip a coordinator to the cloud, see the hub made or woken with the same build id the members show in "build source", then flip back and see the hub put to sleep. I'll post that as needs_user, and report how far the check got.
