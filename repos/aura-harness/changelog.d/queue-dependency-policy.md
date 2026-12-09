### The merge queue checks the dependency policy CI checks

##### Changed

- When an entry changes a harness `Cargo.toml`, `Cargo.lock`,
  `deny.toml` or `workspace-hack/`, the queue's build check runs
  `cargo machete`, `cargo deny check bans licenses sources` and the
  `cargo hakari` checks before building, as CI's jobs do. Before, only
  GitHub ran them, and the queue doesn't wait for GitHub, so main went
  red on them. `AURA_QUEUE_POLICY=0` turns them off.
- The hub installs cargo-machete, cargo-deny and cargo-hakari on the
  merge queue runner, beside cargo-nextest.
- PR CI no longer checks security advisories: its `cargo deny` job
  checks bans, licenses and sources only, and the soft-fail
  `cargo audit` job is gone. `security.yml` still checks advisories on
  pushes to main and weekly, so a new RustSec entry no longer fails
  every PR.

##### Fixed

- The GHCR image build copies `repos/zui`, which the harness uses by
  path; without it cargo couldn't load the workspace.
- The merge queue lands through PRs again, now that the land step waits
  only for the checks main requires.
