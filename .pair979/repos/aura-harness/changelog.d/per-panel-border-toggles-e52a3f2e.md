### Border lines for each panel on its own

##### Added

- Settings › Appearance has a "Panel borders" toggle for each top-level
  panel: the left panel, the main panel, the Kernel panel and the side
  panel. A change shows at once, in every desktop tab, and is kept in
  `~/.aura/appearance.json` with the rest of the appearance. Every
  panel's borders stay on by default.
- `App::set_panel_border(BorderPanel, bool)` for a settings screen;
  `aura_ui::PanelBorders` and `aura_ui::BorderPanel` describe the
  choice (see `docs/theming.md`).

##### Changed

- The to-do drawer, the queue, the plan bar and the benchmark panel
  under the chat keep the rule on their top whatever the toggles say.
  With the main panel's borders off the first of them used to lose it.
- `Appearance::panel_borders` is now `Appearance::borders`, one flag
  per panel. The file still writes `panel_borders` (the main panel's)
  for older builds, and a file with only `panel_borders` sets every
  panel from it.
- `/borders [on|off]` sets every panel at once; bare, it turns them all
  off while all are on, else all on.
