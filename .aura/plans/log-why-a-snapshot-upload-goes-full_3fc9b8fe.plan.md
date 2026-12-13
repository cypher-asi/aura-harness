---
name: Log why a snapshot upload goes full
overview: Every project snapshot build that uploads the whole history logs one tracing line naming why and how many bytes it sent.
created_at: 2026-12-13T02:43:43Z
author: cd5ff498e7e7378b21d59a899883bd68e7b71f6d0c98685fb4000cf1d986aff6
model: claude/claude-opus-5-5
machine: aura-rus911-cd5f
todos:
- id: reason
  content: Add Full reason enum and selection in thin.rs, thread through reuse.rs and project.rs
  status: pending
- id: log
  content: Log one tracing line with reason and size in build_project
  status: pending
- id: test
  content: Unit test reason selection in thin_tests.rs
  status: pending
- id: docs
  content: Doc + changelog entry
  status: pending
- id: ship
  content: fmt, clippy, tests, git_ship
  status: pending
---

# Log why a snapshot upload goes full

Every project snapshot build that uploads the whole history logs one tracing line naming why and how many bytes it sent.

## Todos

- [ ] Add Full reason enum and selection in thin.rs, thread through reuse.rs and project.rs
- [ ] Log one tracing line with reason and size in build_project
- [ ] Unit test reason selection in thin_tests.rs
- [ ] Doc + changelog entry
- [ ] fmt, clippy, tests, git_ship

<!-- end of generated header: edit below -->

## Where the full upload is decided

All project history uploads go through `build_project` in `crates/engine/aura-engine-cloud/src/snapshots/project.rs`, which gets `Shipped::Full` from `BuildOn::start`. The reasons a full bundle goes are spread over `reuse.rs` (last snapshot has no commit), `thin.rs` (no upstream, start commit, bundle failed or stopped) and `BuildOn::start` (thin made for another commit, cold build on the base, resumed builder).

## Change

- Add a `Full` reason enum in `thin.rs` with a `Display` for the log; `Shipped::Full` carries it.
- `thin_history` returns `Result<Thin, Full>`; a pure `skip_reason(from, since)` picks no snapshot commit / start commit / no upstream before bundling, and is unit tested table-driven.
- `ProjectSource.thin` becomes `Result<Thin, Full>`; `BuildOn::start` maps to `Full::OnBase`, `Full::Resumed`, `Full::OtherCommit` or the carried reason.
- `build_project` writes one `tracing::info!` with `project`, `reason` and `bytes`/human size when the shipped value is `Full`. Behaviour is otherwise unchanged; the existing warn lines on bundle failure stay.
- Changelog entry in `repos/aura-harness/changelog.d/` if the folder exists; doc line in `docs/cloud-snapshot-builds.md`.

## Checks

`cargo fmt`, `cargo clippy -p aura-engine-cloud --all-targets -- -D warnings`, `cargo test -p aura-engine-cloud`, then `git_ship`.
