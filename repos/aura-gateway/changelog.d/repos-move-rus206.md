### The gateway lives in `repos/aura-gateway/`

##### Changed

- The gateway moved from `gateway/` to `repos/aura-gateway/`, its files
  unchanged, with a `clippy.toml` of its own (it used the harness's at
  the top before). It deploys from there as the Vercel project
  aura-gateway (`docs/monorepo.md`, 10.9).
