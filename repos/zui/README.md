# zui

A component framework for UIs drawn by a GPU or in a terminal: components
whose logic is apart from their look, a style system with tokens, classes,
variants, states and themes, one motion model every component moves by,
shared behaviors (interaction, drag, scroll, anchoring, focus), layout,
a display list any renderer can draw, and the standard components
(`zui::kit`).

A project of its own in the mono-repo: one crate with its own `Cargo.lock`.
It uses only the standard library and depends on no aura crate; the AURA
app depends on it by path.

- `src/`: the core (`geom`, `event`, `style`, `motion`, `behavior`,
  `component`, `layout`, `paint`) and `src/kit/`, the standard
  components, one folder each, with the default theme and the Aura
  theme (`zui::kit::aura`, from `docs/styleguide.md`).
- `tests/it/`: the integration tests.
- `docs/design.md`: the design: the component model, the style flow,
  the component folder, performance and the decisions.
- `docs/migration.md`: the record of the app's move onto zui.
- `docs/styleguide.md`: Aura's look as tokens (colours, lines, spacing,
  type, layout) with CSS custom properties, taken from what the app draws.

Run `cargo` here (`cd repos/zui`). The merge queue runs its checks
(`.aura/queue-check.sh`), and the harness's for the crates that use it.
