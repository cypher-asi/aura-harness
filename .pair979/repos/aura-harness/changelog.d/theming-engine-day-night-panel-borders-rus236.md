### Day and night themes, kept between runs

##### Added

- A day theme: dark text on a near-white page, with a darker teal
  accent. `/theme` switches between day and night in the terminal and
  the desktop window, and `/theme day` or `/theme night` sets one. The
  whole app changes at once, every desktop tab with it.
- `/borders` turns the lines around the main panels on or off
  (`/borders on|off`); the panels draw without them in a follow-up
  change.
- The choice is kept in `~/.aura/appearance.json`, shared by the
  terminal and the desktop, and the app opens with it next time.
- A small API on `App` for a settings screen: `appearance`,
  `set_appearance`, `set_theme_mode`, `toggle_theme_mode` and
  `set_panel_borders` (see `docs/theming.md`).

##### Changed

- `--theme` on `aura run`, `aura desktop` and `aura-desktop` is now for
  one run only and defaults to the saved choice. It takes `day` or
  `night` as well as the palettes `matrix`, `synthwave` and `minimal`.
