---
name: Clear workspace-hack unused-dependency warnings
overview: Mark workspace-hack as used in the three leaf crates (aura-core-modes, aura-core-workflows, aura-store-snapshot) with `use workspace_hack as _;`. This clears cargo's `unused_dependencies` warning and leaves hakari's manifests untouched.
created_at: 2026-12-02T23:47:19Z
author: 198fe6dd8614b72258485ad915f1695852a5fa8e421015416f8173c4f28b58f6
model: claude/claude-opus-5-5
machine: aura-rus252-198f
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: imports
  content: Add the documented `use workspace_hack as _;` to the three lib.rs files
  status: pending
- id: docs
  content: Note the leaf-crate rule in docs/development.md and add the changelog fragment
  status: pending
- id: verify
  content: Run fmt, workspace clippy (no warnings), tests of the 3 crates, check_file_size, hakari checks
  status: pending
- id: ship
  content: git_ship and report the cause to COO2
  status: pending
---

# Clear workspace-hack unused-dependency warnings

Mark workspace-hack as used in the three leaf crates (aura-core-modes, aura-core-workflows, aura-store-snapshot) with `use workspace_hack as _;`. This clears cargo's `unused_dependencies` warning and leaves hakari's manifests untouched.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add the documented `use workspace_hack as _;` to the three lib.rs files
- [ ] Note the leaf-crate rule in docs/development.md and add the changelog fragment
- [ ] Run fmt, workspace clippy (no warnings), tests of the 3 crates, check_file_size, hakari checks
- [ ] git_ship and report the cause to COO2

<!-- end of generated header: edit below -->

## Why only these three crates warn

Cargo 1.100 has a stable manifest lint, `cargo::unused_dependencies`, which defaults to warn. It reads rustc's unused-externs report: a `--extern` crate counts as used only if rustc resolves it while compiling. No crate in the workspace names `workspace_hack` in code. hakari adds the dependency only so that features unify. Most crates still pass the check because they depend on another workspace crate, which itself depends on `workspace-hack`. When rustc loads that crate's dependencies, it resolves `workspace_hack` through the same `--extern` entry and marks it used.

I checked every manifest. The only three crates whose single path dependency is `workspace-hack` are `aura-core-modes`, `aura-core-workflows` and `aura-store-snapshot`. They are leaves with no other `aura-*` dependency, so nothing resolves `workspace_hack` while they compile. That gives exactly the three warnings, which I reproduced with `cargo clippy -p aura-core-modes -p aura-core-workflows -p aura-store-snapshot --all-targets -- -D warnings`. Any future leaf crate would warn the same way.

## The fix

The dependency is real and has to stay, because `cargo hakari manage-deps` adds it back and CI checks that. So the fix belongs in the source, not the manifest. Each of the three `lib.rs` files gets an underscore import, placed after `#![forbid(unsafe_code)]` and the module list:

```rust
// `workspace-hack` exists only to unify dependency features (cargo-hakari);
// nothing here names it. Without this import, a crate with no other
// workspace dependency trips cargo's `unused_dependencies` lint.
use workspace_hack as _;
```

This is the usual way to tell rustc that a dependency is used on purpose. It changes no API, generates no code and leaves no manifest edited, so `cargo hakari generate --diff` and `manage-deps --dry-run` stay clean. I rejected two alternatives:

- Setting `[lints.cargo] unused_dependencies = "allow"` would hide real unused dependencies across the workspace. It also cannot sit next to `[lints] workspace = true` in a single crate.
- Excluding these crates from hakari would undo feature unification for their serde, thiserror and zstd builds.

None of the three crates has integration tests under `tests/`, so the lib and unit-test targets are the only ones, and both see the import.

Files to edit:

- `crates/core/aura-core-modes/src/lib.rs`
- `crates/core/aura-core-workflows/src/lib.rs`
- `crates/store/aura-store-snapshot/src/lib.rs` (385 lines, so it stays under 500)

## Keeping it from coming back

The "Adding a crate" bullet in `docs/development.md` will get one sentence: a crate whose only workspace dependency is `workspace-hack` adds `use workspace_hack as _;` to its `lib.rs`, with the reason. A changelog fragment goes in `changelog.d/clear-workspace-hack-unused-dependency-w-rus252.md`, under a Fixed heading.

## Verification

All commands run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`, with the full output grepped to confirm no `unused dependency` warning is left.
- `cargo test -p aura-core-modes -p aura-core-workflows -p aura-store-snapshot`, with its output grepped the same way.
- `bash scripts/check_file_size.sh`
- `cargo hakari generate --diff` and `cargo hakari manage-deps --dry-run`, after `cargo install cargo-hakari --locked`, which is not installed on this machine yet. If the install fails, CI's hakari check still covers it, and since no manifest changes, nothing can drift.

Then `git_ship`.
