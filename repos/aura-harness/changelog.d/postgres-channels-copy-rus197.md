### The channels' copy in Postgres (Phase 5)

##### Added

- Channels, their members and their posts are copied to Postgres, sealed,
  with the other stores in every mode that syncs (shadow, read, primary);
  a pass sends only new or changed rows, found by keyed hash, so an
  interrupted copy resumes without repeats. `aura db verify` reports them
  as the `channels` store, and primary starts only when they verify too.
  The default stays `off`; nothing is copied down or deleted locally.
