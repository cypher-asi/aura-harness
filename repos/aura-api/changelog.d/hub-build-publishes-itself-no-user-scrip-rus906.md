### Cloud hubs run the members' build: no hub-build release

##### Changed

- `POST /v1/hub/cloud` takes the cloud build the caller's members run
  (`{"build": {build, sha256, commit, holder, capability}}`). The hub's
  machine fetches it from that build provider or merge queue runner,
  checks its sha256 and keeps an installed aura of that sha256. A made
  hub on another build is refreshed onto it. The capability goes on
  `Exec` stdin into a root-only file and is never stored.
- New refusals, each made before anything is created or counted: 400
  `HUB_BUILD_REQUIRED` (no build, or a value that isn't plain), 422
  `HUB_BUILD_REFUSED` (the holder isn't a shared build provider or runner
  of the org), and 409 `CLOUD_ORG_SHARED` (another user's hub runs in the
  org).

##### Added

- `POST /v1/hub/cloud/sleep` hibernates a made hub. The next make wakes
  it and does only what is due. The view says `asleep`.
- `aura-hub-client`: `CloudBuildSource`, `DeviceApi::sleep_cloud_hub`
  and `CloudHubView::asleep`; `make_cloud_hub` takes the build.

##### Removed

- `AURA_HUB_BUILD_URL`, `AURA_HUB_BUILD_SHA256` and 503
  `HUB_BUILD_UNAVAILABLE`: aura-api no longer reads a published hub
  build.
