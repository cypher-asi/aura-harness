### Cloud hub docs: the hub runs the published release

##### Changed

- `docs/aura-in-the-cloud.md` now says that aura-api makes the cloud hub from the release CI published, restored from its boxd snapshot, and that a made hub keeps its release until it is made again (flip step 3, the hub-updates note, C32). The desktop's existing message for 503 `HUB_RELEASE_UNAVAILABLE` covers the new "no published release yet" answer.
