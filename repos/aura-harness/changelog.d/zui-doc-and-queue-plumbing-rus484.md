### The merge queue checks zui, the new UI component framework

##### Added

- `repos/zui/` is a project of its own: the UI component framework the
  desktop app moves onto (`repos/zui/docs/design.md`). The merge queue
  checks a change there with `cargo fmt --check` and zui's own build or
  test, and the harness crates that use it once the harness depends on
  it. `aura changelog --project zui` works on its changelog.
