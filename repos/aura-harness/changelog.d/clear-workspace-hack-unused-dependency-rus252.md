### Builds no longer warn that `workspace-hack` is unused

##### Fixed

- `cargo clippy` and `cargo test` no longer print "unused dependency
  `workspace-hack`" for `aura-core-modes`, `aura-core-workflows` and
  `aura-store-snapshot`. These three crates have no other workspace
  dependency, so nothing made rustc resolve `workspace-hack` and cargo's
  `unused_dependencies` lint flagged it. Each now marks it used with
  `use workspace_hack as _;`. Their manifests and hakari's are unchanged.
