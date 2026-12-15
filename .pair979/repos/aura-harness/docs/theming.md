# Theming

How the terminal UI and the desktop window get their colors, how the
user switches between day and night and turns the panels' borders on or
off, and the API a settings screen uses to do the same.

## One place for the look

`Theme` (`crates/ui/aura-ui-widgets/src/themes/`) is the only place
colors come from. Widgets read its tokens (`theme.colors.text`,
`.muted`, `.faint`, `.success`, `.surface`, `.syntax_keyword`, ...) and
never name a color. A test draws a busy screen in the day theme and
fails on any cell in a night-only color (`renderer/tests/day_colors.rs`).
The desktop draws the terminal UI's grid and builds its own `Palette`
from the same `Theme` (`aura-desktop/src/grid.rs`), so a theme change
reaches both. The color roles components use over these tokens
(`heading_text`, `item_text`, `button_hover`, ...) and the sizes and
motion beside them are in the [design system](design-system.md).

| Palette | File | Mode |
|---|---|---|
| `cyber` | `themes/cyber.rs` | night, the default |
| `day` | `themes/day.rs` | day |
| `matrix`, `synthwave`, `minimal` | `themes/theme.rs` | night, by name with `--theme` |

`Theme` also carries the choices that are not colors: `mode` (day or
night), `borders` (each panel's) and `panel_borders` (the panel being
drawn), `border_style`, `show_icons`, and so on.

## What the user chose: `Appearance`

`aura_ui::Appearance` (`crates/ui/aura-ui/src/appearance/`) is the
user's choice, with nothing about how it is drawn:

```rust
pub struct Appearance {
    pub mode: ThemeMode,         // Night (default) or Day
    pub borders: PanelBorders,   // each panel's border lines, all on by default
    pub icon_font: bool,         // false by default: the terminal's font
                                 // draws Carbon at the icons' codepoints
}

pub struct PanelBorders { pub left: bool, pub main: bool, pub kernel: bool, pub side: bool }
```

`BorderPanel` names the four top-level panels (`Left`, `Main`, `Kernel`,
`Side`) with the label Settings shows for each.

`icon_font` changes no colour: a terminal that turns it on (Settings ›
Appearance › Icons) writes the icons' private-use characters
(`Icon::hosted`) instead of their plain glyphs, as the desktop does.
`App::host_icons` reads it.

`Theme::for_appearance(&appearance)` turns it into the theme to draw
with. `ThemeChoice` adds the palette a run asked for with `--theme`,
which holds until the user picks a mode.

### Where it is kept

`$AURA_HOME/appearance.json` (`~/.aura/appearance.json`), or the data
directory when there is no home (`aura_app::session::appearance_file`).
It is the user's choice, not a project's, so the terminal and the
desktop share it. Every field is optional: a missing, corrupt or
oversized file reads as the default, and a file from a newer build with
more fields still reads. Writes go to a temporary file renamed into
place. The terminal and the desktop don't sync while both run; the last
change made is the one the next run opens with.

The file keeps the borders twice: `borders`, one flag per panel, and
the older `panel_borders`, written as the main panel's flag. A file
with only `panel_borders` sets every panel from it, and an older build
reads `panel_borders` and ignores the rest.

## Changing it: the API

On `aura_ui_terminal::App`, the state every front end shares:

| Call | What it does |
|---|---|
| `appearance() -> Appearance` | The current choice. |
| `set_appearance(Appearance)` | Change it, as the user asked. |
| `set_theme_mode(ThemeMode)` | Day or night. |
| `toggle_theme_mode() -> ThemeMode` | Switch, returning the new mode. |
| `set_panel_borders(bool)` | Every panel's borders on or off. |
| `set_panel_border(BorderPanel, bool)` | One panel's borders on or off. |
| `set_icon_font(bool)` | Whether the terminal's font draws Carbon's icons. |
| `restore_appearance(Appearance)` | Show it without counting it as a change (startup, other tabs). |
| `take_appearance_change() -> Option<Appearance>` | For front ends: the change since the last call. |

A settings screen calls the `set_*` methods and nothing else. The front
end takes the change on its next frame, draws with the new theme, shows
it in every desktop tab and writes the file:

- terminal: `Terminal::with_appearance` and `terminal/appearance.rs`;
- desktop: `shell/appearance.rs`, from the start of `Shell::refresh`.

The commands `/theme [day|night]` and `/borders [on|off]` go through the
same calls (`app/slash/appearance.rs`). `/borders` sets every panel at
once; bare, it turns them all off while all are on, else all on. One
panel at a time is Settings › Appearance › Panel borders.

## Panel borders

Each top-level panel has its own toggle: the left panel (agents, or the
areas of Settings and Profile), the main panel (the chat column with
everything opened over it, the sections and the input under it, a
Settings page and a workflow's canvas), the Kernel panel and the side
panel (with a channel's or a workflow's panel in the right column).
`renderer/panel_themes.rs` gives each panel the theme it draws with,
`Theme::for_panel`, whose `panel_borders` is that panel's flag.

With a panel's borders off its lines go blank and nothing else moves:
the panels keep their size, so layout, clicks, scrollbars and the
desktop's bands and folds stay where they were.

- A panel's body (`renderer/chrome.rs`, `body_block`) draws a blank
  border; its scrollbar keeps its thumb and drops the track.
- A title bar (`renderer/header/draw.rs`) keeps only the dividers
  between its tabs and buttons, and the accent outline of the shown
  tab. A bar the desktop draws sits on blank rows.
- The parts stacked under the chat (queued messages, bench progress,
  plan bar, to-do drawer and the input, `chrome::stacked_block`) drop
  their sides and keep the rule under each.
- The sections inline in the main panel (plan bar, to-do drawer, bench
  progress, queue) always keep the rule on their top: while any is
  shown the chat body keeps its bottom line (`Theme::body_bottom_rule`),
  and each section's own bottom rule tops the next.

Popups, menus, notices and dialogs keep their outlines: they float over
the panels and need an edge.

## Day in a terminal

A terminal leaves cells drawn without a background (`Color::Reset`) in
its own background, which is usually dark. In day mode the terminal
front end fills those cells with the theme's background and text after
each render (`Theme::fills_background`). It is done there and not in
`render`, because the desktop finds the panels' empty title bars by
their unpainted cells. Day needs a terminal with true color.

## Adding to it

- **A new palette:** a file beside `day.rs` with a `ThemeColors` for
  every token, and an arm in `Theme::by_name` (and in
  `Theme::for_appearance` if a mode should pick it). No widget changes.
- **A new option:** a field on `Appearance` with a serde default, the
  `Theme` field it sets in `Theme::for_appearance`, and the widgets that
  read it. Old files keep reading.
- **A new token:** a field on `ThemeColors`, set in every palette, read
  where the hard-coded color was.
