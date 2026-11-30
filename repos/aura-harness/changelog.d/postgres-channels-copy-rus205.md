### The channels' copy in Postgres (Phase 5, fourth store)

##### Added

- Channels, their members and their posts are copied to Postgres with
  the other stores, in every mode that syncs; a pass sends only new or
  changed rows. `aura db verify` reports them as the `channels` store.
  The default stays `off`.
