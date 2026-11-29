### aura-db is a project of its own: queue, changelog and owners

##### Added

- `aura-db/`, the Postgres data layer, is a third project beside the
  harness and the gateway, with its own changelog (`aura-db/changelog.d/`,
  `aura-db/CHANGELOG.md`, `aura changelog --project aura-db`) that
  `git_ship` and the repo's changelog test guard. The merge queue runs its
  checks once `aura-db/Cargo.toml` exists, and the harness's too once the
  harness depends on it. CODEOWNERS and the agents' ship rule name it.

##### Changed

- `docs/monorepo.md` records the remaining layout decisions: `aura-db` at
  the top level until the `repos/` move, which then is a plain `git mv`.
