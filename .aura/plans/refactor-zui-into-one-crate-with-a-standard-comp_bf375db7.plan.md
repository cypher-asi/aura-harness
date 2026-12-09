---
name: Refactor zui into one crate with a standard component flow
overview: Merge zui and zui-kit into a single `zui` crate (kit as `zui::kit`), then add a React/CSS-style component model and a faster style flow, then move every kit component onto one folder layout. Three phases, each through the merge queue, with no change in how the app behaves or looks.
created_at: 2026-12-09T05:50:11Z
author: 0aa279e1ba37c403c634965fbd22e60144394b9a3cf35314edbc4473a5b6f1f6
model: claude/claude-opus-5-5
machine: aura-rus764-0aa2
todos:
- id: p1-merge
  content: 'Phase 1: flatten repos/zui into one crate, kit as zui::kit, update dependents, lockfile, queue tests, docs; write design.md plan; ship and wait for merge'
  status: pending
  phase: Phase 1
- id: p2-core
  content: 'Phase 2: Keyed + Cx::forward, Node slots, indexed cascade, Arc key, non-boxed walk, frame.rs; tests; ship and wait'
  status: pending
  phase: Phase 2
- id: p3-kit
  content: 'Phase 3: every kit component onto the standard folder layout with class constants, view.rs, slots, forward; remove shims; ship'
  status: pending
  phase: Phase 3
- id: report
  content: Report to COO2 with example component, choices and follow-ups
  status: pending
  phase: Phase 3
---

# Refactor zui into one crate with a standard component flow

Merge zui and zui-kit into a single `zui` crate (kit as `zui::kit`), then add a React/CSS-style component model and a faster style flow, then move every kit component onto one folder layout. Three phases, each through the merge queue, with no change in how the app behaves or looks.

## Todos

- [ ] Phase 1: flatten repos/zui into one crate, kit as zui::kit, update dependents, lockfile, queue tests, docs; write design.md plan; ship and wait for merge
- [ ] Phase 2: Keyed + Cx::forward, Node slots, indexed cascade, Arc key, non-boxed walk, frame.rs; tests; ship and wait
- [ ] Phase 3: every kit component onto the standard folder layout with class constants, view.rs, slots, forward; remove shims; ship
- [ ] Report to COO2 with example component, choices and follow-ups

<!-- end of generated header: edit below -->

## Phase 1: one crate

`repos/zui` becomes a single package (`Cargo.toml`, `src/`, `tests/it/`) instead of a two-crate workspace. zui-kit's components move to `src/kit/<name>/` and its default theme to `src/kit/theme.rs`, exposed as `zui::kit::*` and `zui::kit::theme()`. The four harness crates drop `zui-kit`, point `zui` at `../../../../zui`, and rewrite `zui_kit::` to `zui::kit::`. The harness `Cargo.lock`, the queue-check tests' file paths, `Project::ZUI`'s path test, the monorepo doc, the harness design docs and zui's README all follow. `docs/design.md` is rewritten as the current design plus this refactor's plan; the finished app migration (batches 0 to 11) moves to `docs/migration.md`.

## Phase 2: component model and style flow (core)

- Composition: a `Keyed` trait for props and `Cx::forward::<C>` so a parent sends an event to a child at that child's bounds from the last frame.
- Children: `Node::slot()` marks where a component puts its children, and `Node::fill_slot(children)` moves the owner's nodes in, so nodes are never cloned out of props.
- Style flow: the sheet keeps its rules in cascade order and indexed by class, so resolving a node needs no allocation or sort.
- Per-frame cost: `Key` is backed by `Arc<str>` (cheap to clone), `Node::walk` uses no boxed iterators, `shown_text` borrows when there are no capitals, and `Frame`/`render` move out of `lib.rs`.

## Phase 3: every component on one layout

Each `kit/<name>/` has `mod.rs` (docs, props, state, messages, the `impl Component`), `view.rs` (the pure view, or `decorate` for a specialisation), `style.rs` (class constants and `rules()`) and `tests.rs`. Extra files are named for their concern. Class names are constants that view, rules and tests share. Panel, Collapsible and Popup take children through slots. Composites forward through `Cx::forward`. Modal's field types go to `field.rs`, and its key and pointer handling to `update.rs`. Any leftover shim is deleted.
