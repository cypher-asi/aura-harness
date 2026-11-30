### The cloud state's copy in Postgres (Phase 5)

##### Added

- The hub's cloud state in `AURA_HOME/cloud` (where each agent runs,
  `placements.json`; the snapshot index, `snapshots.json`; the work saved
  at each machine's last sleep, `<agent>/at-sleep.json`) is copied to
  Postgres, sealed, in every mode that syncs, and `aura db verify`
  reports it as the `cloud` store. Primary starts only when it verifies
  too. Git bundles, recovery patches, build logs and saved patches over
  50 MiB stay files. The default stays `off`; nothing is copied down and
  no local file is changed.
