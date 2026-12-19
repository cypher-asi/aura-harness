### Cloud hubs and static runners use the release CI published

##### Changed

- `POST /v1/hub/cloud` makes the hub from the release CI published (`POST /v1/cloud/images`), the one cloud VM launches use. The hub's machine is restored from that release's boxd snapshot (boxd's restore timer is then disarmed), and its setup job checks that the installed aura has the release's sha256 before it installs the hub's unit. Nothing is downloaded from a holder and no capability is involved.
- With no release published, or one boxd can't restore, `/v1/hub/cloud` answers 503 `HUB_RELEASE_UNAVAILABLE` ("No published cloud release is available yet.") and makes or counts nothing.
- A made hub keeps the release it was made from. A newer release applies when the hub is destroyed and made again, and until then the answer's `reason` says one is published. A POST still wakes an asleep hub.
- Merge queue runners from the static slot roster (`AURA_API_CLOUD_SLOTS`) are restored from the published release and check its sha256, with no download capability. A runner records its release in its `aura.release` and `aura.build` labels and its sealed install receipt binds it, so a newer publish never orphans a bound runner. Without a published release, `prepare` answers 503 `HUB_RELEASE_UNAVAILABLE`.
- The roster may no longer set `aura.release` or `aura.build`. Static machines made before this change carry no `aura.build` label and must be enrolled again.

##### Removed

- `AURA_API_CLOUD_RELEASES`. aura-api no longer reads it; a value left in a deployment is ignored and can be deleted. Nothing needs to be set instead.
- 422 `HUB_BUILD_REFUSED`, which only judged a configured release's holder.
