### Cloud hubs: refresh, and no attempt without a build

##### Added

- `POST /v1/hub/cloud` for a made hub refreshes it when due: a key over
  60 days old is rotated (the new one handed over before the old one is
  deleted), and a newer published build is installed. A refresh is not an
  attempt, and one that stops leaves the hub running as it was.

##### Changed

- A new attempt reads the hub build's sha256 first: when the build isn't
  published, 503 `HUB_BUILD_UNAVAILABLE`, with no machine made and no
  attempt counted against the day's limit.
