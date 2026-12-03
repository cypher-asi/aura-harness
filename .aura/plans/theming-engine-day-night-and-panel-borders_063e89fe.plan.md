---
name: 'Theming engine: day/night and panel borders'
overview: 'Add one appearance model (day/night mode and panel borders) that persists in AURA_HOME, drives the existing Theme tokens in both the terminal UI and the desktop window, and can be changed at runtime through a small App API and the `/theme` and `/borders` commands. Land it in three small merge-queue PRs: the engine, the borders option, then the leftover hard-coded colors.'
created_at: 2026-12-02T19:55:43Z
author: 92b5d887516942c63956a8238420dd0105323a474f50034b213db275cdb6092b
model: claude/claude-opus-5-5
machine: aura-rus236-92b5
todos:
- id: appearance-model
  content: 'Add aura-ui appearance module: ThemeMode, Appearance, load/save, AppearanceFile, tests'
  status: pending
- id: theme-tokens
  content: Add Theme mode/panel_borders, day palette, for_appearance, by_name aliases, contrast tests
  status: pending
- id: app-api
  content: Add App appearance API and /theme, /borders slash commands with tests
  status: pending
- id: terminal-frontend
  content: 'Wire Terminal and aura-cli runner: load from AURA_HOME, apply changes, Day background fill, --theme override'
  status: pending
- id: desktop-frontend
  content: 'Wire desktop shell: open file, apply/broadcast changes, palette rebuild, tab settings, options, tests'
  status: pending
- id: docs-ship-1
  content: Write docs/theming.md, cli.md row, changelog; message RUS233/234/235 and shell member; ship PR 1
  status: pending
- id: borders
  content: 'PR 2: honor panel_borders in chrome body_block, scrollbar track, header frame, queue/bench panels; tests; ship'
  status: pending
- id: leftovers
  content: 'PR 3: syntax_keyword token, aura glow, image preview, desktop palette fallbacks, Day-mode color test; ship'
  status: pending
- id: report
  content: 'Report to COO2: what landed, Settings API, what is left'
  status: pending
---

# Theming engine: day/night and panel borders

Add one appearance model (day/night mode and panel borders) that persists in AURA_HOME, drives the existing Theme tokens in both the terminal UI and the desktop window, and can be changed at runtime through a small App API and the `/theme` and `/borders` commands. Land it in three small merge-queue PRs: the engine, the borders option, then the leftover hard-coded colors.

## Todos

- [ ] Add aura-ui appearance module: ThemeMode, Appearance, load/save, AppearanceFile, tests
- [ ] Add Theme mode/panel_borders, day palette, for_appearance, by_name aliases, contrast tests
- [ ] Add App appearance API and /theme, /borders slash commands with tests
- [ ] Wire Terminal and aura-cli runner: load from AURA_HOME, apply changes, Day background fill, --theme override
- [ ] Wire desktop shell: open file, apply/broadcast changes, palette rebuild, tab settings, options, tests
- [ ] Write docs/theming.md, cli.md row, changelog; message RUS233/234/235 and shell member; ship PR 1
- [ ] PR 2: honor panel_borders in chrome body_block, scrollbar track, header frame, queue/bench panels; tests; ship
- [ ] PR 3: syntax_keyword token, aura glow, image preview, desktop palette fallbacks, Day-mode color test; ship
- [ ] Report to COO2: what landed, Settings API, what is left

<!-- end of generated header: edit below -->

## How theming works today

Most of the work is already done. The terminal UI draws almost everything from `Theme` in `crates/ui/aura-ui-widgets/src/themes/` (about 740 reads of `theme.colors.*`). The desktop draws the same ratatui grid and builds its `Palette` from that `Theme` (`aura-desktop/src/grid.rs`, `Palette::from_theme`). The theme is fixed at startup: `--theme <name>` picks `cyber`, `matrix`, `synthwave` or `minimal`. The terminal's `Terminal` and the desktop's `Shell` each own a `Theme` and pass it to `aura_ui_terminal::render` every frame.

What is missing:
- There is no light palette, and nothing that switches palettes while the app runs.
- Nothing is persisted.
- Panel borders always draw. They come from `renderer/chrome.rs` (`body_block`, `border_color`, the scrollbar track) and `renderer/header/draw.rs` (each bar's frame). The desktop draws its title-bar boxes itself, but the panel lines are grid glyphs, so whatever the terminal UI hides, the desktop hides too.
- A few colors skip the theme: the syntax roles in `components/syntax/mod.rs` (`PURPLE`, `CYAN`, `GRAY`), the aura glow in `animation/aura.rs`, `image_preview` (`Color::DarkGray`) and the desktop palette's fallbacks.
- In a terminal, empty cells keep the terminal's own background (`Color::Reset`). A light palette on a dark terminal would be unreadable unless those cells are filled.

## The engine

**Settings model (`aura-ui`, which draws nothing).** A new module `crates/ui/aura-ui/src/appearance.rs` holds:
- `ThemeMode { Night, Day }`, serialized as `"night"` and `"day"`, with `"dark"` and `"light"` accepted as aliases. It also gets a `from_name` parser.
- `Appearance { mode: ThemeMode, panel_borders: bool }`. It is `Copy` and `#[serde(default)]`, so later options can be added without breaking old files. The defaults are Night with borders on, which matches today's look.
- `APPEARANCE_FILE = "appearance.json"`, plus `Appearance::load(path)` and `save(path)`. Loading reads a missing, corrupt or oversized file as the default. Saving creates the parent folder, writes a temp file and renames it into place, the way `LastSelection` does.
- `AppearanceFile { path: Option<PathBuf>, saved }`. It has `open`, `appearance` and `keep(now)`, and `keep` writes only when the value changed, the way the desktop's `SelectionFile` does. A failed write is logged once and not retried every frame.

**Where it is kept.** The theme is a preference of the user, not of the project, so it lives in `$AURA_HOME/appearance.json` (`~/.aura`). The fallback is the session's data folder when `AuraHome::resolve` fails. A helper `aura_app::session::appearance_file(&SessionOptions)` sits next to `data_dir`, so the CLI and the desktop resolve the same path. The terminal and the desktop therefore share one file.

**Theme tokens (`aura-ui-widgets/src/themes/`).** This is still the one place that defines colors.
- `Theme` gains `mode: ThemeMode` and `panel_borders: bool`.
- A new `themes/day.rs` adds the light palette for every `ThemeColors` token. It uses a near-white background, dark grays for text, light grays for surfaces and the selection, and a darker teal accent (about `#008573`) so the accent stays readable on white.
- `Theme::for_appearance(&Appearance)` returns `cyber` for Night and `day` for Day, with the border flag set. `Theme::by_name` also learns `day`/`light` and `night`/`dark`.
- `Theme::fills_background()` is true for Day. Adding a new theme later means one palette file plus one match arm, and widgets don't change.

**Runtime API (`aura-ui-terminal` `App`, in a new `app/appearance.rs`).** The Settings app will use these:
- `appearance() -> Appearance`
- `set_appearance(Appearance)`, plus the shortcuts `set_theme_mode(ThemeMode)`, `toggle_theme_mode()` and `set_panel_borders(bool)`. Each one records a pending change.
- `restore_appearance(Appearance)`, which front ends use at startup and to sync other tabs. It records nothing.
- `take_appearance_change() -> Option<Appearance>`, which front ends poll once per frame.

`aura-ui-terminal` re-exports `Appearance`, `ThemeMode`, `AppearanceFile` and `APPEARANCE_FILE`.

**Front ends.**
- **Terminal** (`terminal/mod.rs` plus `aura-cli/src/runner.rs`). The runner loads the file on the blocking pool, as it does the last selection, and hands the `AppearanceFile` to `Terminal`. Before each draw, `Terminal` takes any pending change, rebuilds its `Theme` and keeps the file. In Day mode, a pass after `render` fills cells whose `bg` or `fg` is `Reset` with the theme's background and foreground. That pass happens only in `Terminal`, never in `render`, because the desktop relies on `Reset` to find empty bars (`chrome::unpainted`). Night stays exactly as today.
- **Desktop** (a new `shell/appearance.rs`, with one call from `refresh` and one field on `Shell`). The shell opens the file in `Shell::new`. At the start of `refresh`, it takes a change from any tab, rebuilds `tui_theme` and `palette`, calls `restore_appearance` on every tab, keeps the file and marks the window dirty. Tab `Settings` carry the current appearance, so new tabs open with it. `shell::Options` gains `appearance_file`, which is `None` in the demo and in tests.
- **`--theme`** becomes optional on `aura run`, `aura desktop` and the `aura-desktop` binary. A mode word (`day`, `night`, `light`, `dark`) sets the mode for this run. A palette name (`matrix`, ...) picks that palette for this run. Neither is saved until the user changes something.

**Commands for the user, until the Settings app lands.** These go in a new `app/slash/appearance.rs` and in `SLASH_COMMANDS`:
- `/theme` switches between day and night. `/theme day|night|light|dark` sets one. A notice says which mode is now on.
- `/borders` turns panel borders on or off. `/borders on|off` sets them.

Both commands work in the terminal and the desktop, and both persist.

## Panel borders

When borders are off, the panels keep their geometry. The one-cell gutter stays and only the lines go blank. That way layout, hit testing, scrollbars and the desktop's bands, folds and bar detection don't change.
- `chrome::body_block` uses `ratatui::symbols::border::EMPTY` instead of `PLAIN` and the hosted `├┤` set.
- `render_scrollbar` and `app/scrollbar.rs` drop the `│` track but keep the thumb.
- `header/draw.rs` (`draw_frame`, `draw_hosted_frame`) skips the outer frame and keeps only the dividers between tabs and the accent outline of the shown tab.
- `queue_panel` and `bench_panel`, which are panel bodies, follow the same flag.

Popups, menus, notices, the input box, the plan bar and the to-do drawer keep their outlines. They are components inside or over a panel, not panels, and they need an edge to read as floating. This is the safe default; `Theme.panel_borders` is the single switch if more should follow. The desktop's own tab boxes stay, and its `chrome::is_empty` already accepts blank frame rows.

## Leftover hard-coded colors

- Add a `syntax_keyword` token to `ThemeColors`, purple at night and a darker violet by day. `Role::style` uses it, `success` for the accent roles and `muted` for comments.
- `aura_ring` takes its glow from the caller's theme accent instead of `CYAN`.
- `image_preview` uses `theme.colors.faint`.
- The desktop `Palette::from_theme` fallbacks become the theme's own values.
- A test renders a few screens in Day mode and checks that no cell uses a night-only color.

## Landing order and coordination

The work lands as three PRs through the merge queue, rebasing on main between them. Each PR carries its changelog fragment in `repos/aura-harness/changelog.d/`.
1. **Engine.** The appearance model, persistence, the tokens and day palette, the App API, both front ends, `/theme` and `/borders` (borders only stored here), `docs/theming.md` describing the API, and the `docs/cli.md` `--theme` row. This PR is on the current branch.
2. **Borders.** The panel border rendering described above, with tests.
3. **Leftovers.** The remaining hard-coded colors and the Day-mode check.

Before shipping PR 1, I'll message:
- RUS233: I won't edit `renderer/chat_panel/` or `desktop/chat/`. Their wgpu chat panel should read `Palette`/`Theme` every frame, because both can now change at runtime, and their layout cache already keys on the theme.
- RUS235: their new components should take colors from `&Theme`.
- RUS234: icon colors should come from `&Theme`.
- The shell-restructure member: the API above is what the Appearance section should call.

The desktop's `shell/mod.rs` and `refresh.rs` are busy files, so my edits there stay to a field and a call.

## Tests

- `aura-ui`: a serde round trip, the aliases, unknown and missing fields, missing, corrupt and oversized files read as the default, an atomic save into a new folder (`tempfile`), and `AppearanceFile::keep` writing only on a change.
- `aura-ui-widgets`: `for_appearance` picks the palettes and the border flag, and the day palette's text, list and accent colors meet contrast floors against its background (4.5:1 for text, 3:1 for the accent).
- `aura-ui-terminal`: `/theme` and `/borders` with and without arguments, a bad argument warns, `take_appearance_change` fires once, the Day fill pass fills only `Reset` cells, and (in PR 2) a render with borders off has no line glyphs in panel frames while the inner rects stay the same and the scrollbar thumb still draws.
- `aura-desktop`: a change in one tab updates `palette.bg` and every tab's appearance, new tabs inherit it, and bars are still found with borders off.
- `aura-cli`: parsing the `--theme` override.

Each PR runs `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test` for the touched crates, `scripts/check_file_size.sh`, and `cargo hakari generate && cargo hakari manage-deps` if any dependency changes. No new dependencies are expected.

## What could go wrong

- **Busy files and conflicts.** Other agents are editing desktop files in parallel. Keeping changes in new modules and rebasing often limits conflicts.
- **Terminals without truecolor.** Day mode looks wrong in a terminal that can't show RGB colors. It is opt-in, and Night is unchanged.
- **Running both apps at once.** The terminal and the desktop share one file but don't sync live: the last change made wins at the next start.
