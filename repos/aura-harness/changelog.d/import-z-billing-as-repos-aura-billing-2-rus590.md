### The merge queue checks z-billing, the imported billing service

##### Added

- `repos/z-billing/` is a project of its own. The merge
  queue checks a change there with `cargo fmt --check` and its build or
  test with `--all-features`, and `aura changelog --project z-billing`
  works on its changelog.
