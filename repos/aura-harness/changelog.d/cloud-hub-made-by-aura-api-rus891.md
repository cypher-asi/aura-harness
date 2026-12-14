### Your cloud hub is made by Aura, with no prompt and no boxd key

##### Changed

- Flipping a channel coordinator's switch to "Run in the cloud" now makes
  your cloud hub at the first flip, when you have none: no offer, no
  second flip. The coordinator moves as before, and a "Making your cloud
  hub" console in its chat shows each step as aura-api reports it.
  Flipping back brings the coordinator home; a hub already made keeps
  running.
- Cloud hubs are made by aura-api in Aura's own boxd account
  (`POST /v1/hub/cloud`), with your ZID sign-in. Your computer needs no
  boxd key for it and never reaches the hub's machine.
- `aura cloud activate` calls the same route and prints each step;
  `--yes` is still accepted. `--admin-key-stdin` and `--hub-key-stdin`
  are removed.

##### Added

- `aura hub cloud-setup unit|check|key-file|machine-file` (hidden): what
  aura-api runs on a new hub's machine, so the hub's unit, checks and key
  files stay written once in `aura-engine-cloud`.
- `.github/ci-workflows/hub-build.yml`: publishes the cloud build hubs run
  to the `hub-build` release (installed with
  `scripts/install-ci-workflows.sh`).

##### Removed

- The device-side activation (`hub_activate`'s own boxd key, the review
  and its confirmation in the app).
