### zui is one crate

##### Changed

- `zui` and `zui-kit` are merged into one crate, `zui`, at `repos/zui`.
  The standard components and the default theme are `zui::kit`
  (`zui::kit::Button`, `zui::kit::theme()`).
- `docs/design.md` is the design and the plan of the refactor: the
  component model modelled on React, the style flow modelled on CSS,
  the component folder every component follows, and how zui stays
  fast. The app's migration onto zui is now `docs/migration.md`.
