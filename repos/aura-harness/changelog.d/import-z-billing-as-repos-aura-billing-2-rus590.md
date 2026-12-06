### The merge queue checks aura-billing, the imported billing service

##### Added

- `repos/aura-billing/` (z-billing) is a project of its own. The merge
  queue checks a change there with `cargo fmt --check` and its build or
  test with `--all-features`, and `aura changelog --project aura-billing`
  works on its changelog.
