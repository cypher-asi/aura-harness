### aura-api makes a cloud hub from the desktop's private build provider, without a hub key

##### Changed

- `POST /v1/hub/cloud` accepts a build from a build provider or merge
  queue runner private to the boxd account aura-api's `BOXD_API_KEY`
  belongs to, which is how a desktop makes them. A shared holder is now
  refused (it may be another org member's machine), and so is one the
  key can't see, saying it belongs to another account. `BOXD_API_KEY`
  must be a `member` key of the account whose desktop holds the builds
  (`aura-in-the-cloud.md` C33).
- A cloud hub is made without a boxd key of its own, because boxd lets
  no API key mint one: the `key` step only tells the hub its machine.
  Nothing is minted, fenced, rotated or deleted, so a made hub is no
  longer restarted on every flip for an "old key" (C34).
