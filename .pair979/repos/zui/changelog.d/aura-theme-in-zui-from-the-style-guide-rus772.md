### The Aura theme in zui

##### Added

- `zui::kit::aura`: the AURA app's look from its style guide as a zui
  theme. The night palette (`cyber`, accent `#01f4cb`) as named
  colours, `Palette<C>` with the one table from each colour role to its
  token, the guide's spacing, 3 px corners, motion, and its type: Geist
  Mono (`FONT_MONO`) for labels, headings and code, Inter (`FONT_SANS`)
  for body text and prose. `aura::theme()` is the kit's rules over
  those tokens in cells; `window_lengths` and `type_scale` give a window
  its pixel sizes.
- `docs/design.md` section 10 describes the theme and records which
  value it took wherever the app's terminal and desktop themes
  disagreed.
