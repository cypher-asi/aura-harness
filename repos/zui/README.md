# zui

A component framework for UIs drawn by a GPU or in a terminal: components
whose logic is apart from their look, a style system with tokens, classes,
variants, states and themes, one motion model every component moves by,
shared behaviors (interaction, drag, scroll, anchoring, focus), layout and
a display list any renderer can draw.

A project of its own in the mono-repo, with its own Cargo workspace and
`Cargo.lock`. It uses only the standard library and depends on no aura
crate; the AURA app depends on it by path.

- `crates/zui/`: the core.
- `crates/zui-kit/`: the standard components, one folder each.
- `docs/design.md`: the design, its decisions and the app's migration.
- `docs/styleguide.md`: Aura's look as tokens (colours, lines, spacing,
  type, layout) with CSS custom properties, taken from what the app draws.

Run `cargo` here (`cd repos/zui`). The merge queue runs its checks
(`.aura/queue-check.sh`), and the harness's for the crates that use it.
