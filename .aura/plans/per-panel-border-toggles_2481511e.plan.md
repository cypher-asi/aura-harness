---
name: Per-panel border toggles
overview: Replace the single "panel borders" appearance switch with one on/off choice per top-level panel (Left, Main, Kernel, Side). Settings › Appearance shows one row per panel, the choice persists in appearance.json in a form older builds still read, and the main panel's inline sections (plan bar, to-do drawer, bench panel, queue) always keep their top rule.
created_at: 2026-12-04T03:27:05Z
author: e52a3f2e1dec567cc77ef1415bf7240f28b05c1009179daac591242c07079e3f
machine: local
todos:
- id: start
  content: git_start_task per-panel-border-toggles
  status: completed
- id: model
  content: 'aura-ui: BorderPanel, PanelBorders, Appearance.borders with legacy-compatible stored form, exports, tests'
  status: completed
- id: theme
  content: 'Widgets Theme: borders, body_bottom_rule, with_borders, for_panel; update palettes, choice.rs, tests'
  status: completed
- id: app
  content: Terminal App API, settings rows per panel, RowAction::PanelBorder, /borders, Looks::of; update tests
  status: completed
- id: render
  content: 'Renderer: per-panel themes at panel entry points, main-panel bottom rule over inline sections'
  status: completed
- id: render-tests
  content: 'Renderer tests: per-panel isolation and inline top border across all 16 combos'
  status: completed
- id: desktop
  content: Update aura-desktop appearance tests
  status: completed
- id: docs
  content: Update theming.md, STYLEGUIDE, appearance module docs, changelog.d entry
  status: completed
- id: checks
  content: fmt, clippy -D warnings, tests, file-size check
  status: completed
- id: ship
  content: git_ship and report to COO1
  status: completed
---

# Per-panel border toggles

Replace the single "panel borders" appearance switch with one on/off choice per top-level panel (Left, Main, Kernel, Side). Settings › Appearance shows one row per panel, the choice persists in appearance.json in a form older builds still read, and the main panel's inline sections (plan bar, to-do drawer, bench panel, queue) always keep their top rule.

## Todos

- [x] git_start_task per-panel-border-toggles
- [x] aura-ui: BorderPanel, PanelBorders, Appearance.borders with legacy-compatible stored form, exports, tests
- [x] Widgets Theme: borders, body_bottom_rule, with_borders, for_panel; update palettes, choice.rs, tests
- [x] Terminal App API, settings rows per panel, RowAction::PanelBorder, /borders, Looks::of; update tests
- [x] Renderer: per-panel themes at panel entry points, main-panel bottom rule over inline sections
- [x] Renderer tests: per-panel isolation and inline top border across all 16 combos
- [x] Update aura-desktop appearance tests
- [x] Update theming.md, STYLEGUIDE, appearance module docs, changelog.d entry
- [x] fmt, clippy -D warnings, tests, file-size check
- [x] git_ship and report to COO1

<!-- end of generated header: edit below -->

## How it works today

The user's look lives in `aura_ui::Appearance` (`crates/ui/aura-ui/src/appearance/mod.rs`): `mode`, one `panel_borders: bool` and `icon_font`, kept as JSON in `~/.aura/appearance.json`. `Theme::for_appearance` (`aura-ui-widgets/src/themes/theme.rs`) copies the bool into `Theme::panel_borders`, and the terminal renderer reads only that bool in six places: `body_block`, `stacked_block` and `render_scrollbar` in `renderer/chrome.rs`, the bar frame in `renderer/header/draw.rs`, and `join_divider` in `renderer/input/draw.rs`. The desktop paints the same character grid, so it follows for free.

The app draws four bordered top-level panels, matching the existing `Pane` enum: the left panel (Agents, or the area list on Settings/Profile), the main panel (Chat column, the Settings page, the workflow canvas and everything opened over the chat), the Kernel panel (top of the right column) and the Side panel (bottom of the right column, the channel INFO/QUEUE panel, or the workflow panel).

The inline sections under the chat (plan bar, to-do drawer, bench panel, queue) draw only their sides and bottom with `stacked_block`; their top line is the chat body's bottom border. With borders off that body border is blank, so the first section loses its top rule today. That is the bug the exception asks us to fix.

## The new setting

In `aura-ui`, a new module `appearance/borders.rs` adds:

- `BorderPanel` enum `{ Left, Main, Kernel, Side }` with `ALL` and `label()` ("Left panel", "Main panel", "Kernel panel", "Side panel").
- `PanelBorders { left, main, kernel, side: bool }`. It uses `#[serde(default)]` and `Default` sets every field to true. It gets `all(on)`, `of(panel)`, `with(panel, on)` and `all_on()`.

`Appearance` replaces `panel_borders: bool` with `borders: PanelBorders`. The default is still every panel on, so nothing changes for existing users. Both new types are re-exported from `aura_ui` and from `aura_ui_terminal`'s `lib.rs`.

**File compatibility.** `Appearance` serializes through a private `StoredAppearance` (`#[serde(from, into)]`). It writes `mode`, the legacy `panel_borders` set to the main panel's choice, `icon_font` and a new `borders` object. On read, `borders` wins when present; otherwise the legacy bool sets every panel. A file from before this change therefore keeps its meaning, and an older build reading a new file ignores `borders` and still gets its mode and a sensible border choice. A missing field inside `borders` reads as on.

## Theme and drawing

`Theme` gains `borders: PanelBorders` (the per-panel choice) and `body_bottom_rule: bool`. `panel_borders: bool` stays, and now means whether the panel being drawn shows its lines, so the six readers keep working unchanged. New and changed methods:

- `with_borders(PanelBorders)` sets `borders`, and sets `panel_borders` to the main panel's value.
- `with_panel_borders(on)` now sets all panels, so existing tests and `--theme` paths still work.
- `for_panel(BorderPanel) -> Theme` returns a clone with `panel_borders = borders.of(panel)` and the rule flag cleared.
- `for_appearance` and `chosen` use `with_borders`.
- The struct literals in `cyber.rs`, `day.rs` and `Theme::new` add the default field values.

In `renderer/mod.rs`, `render` builds the main panel's theme once: `theme.for_panel(Main)`, with `body_bottom_rule` set when the Chat column has any inline-section row of non-zero height. That only happens on Home, because `shell_column_rows` gives these rows zero height elsewhere. This main theme is passed to everything in the Chat column: the content panels call, the overlays, the stack under the chat and the popups. The left, Kernel and Side panels get `for_panel(...)` at their entry points:

- In `render_content_panels`: the Agents panel gets Left, the Record panel Kernel and the Sandbox panel Side.
- In `shell::render_shell_screen`: `render_area_list` gets Left.
- In `workflow::render_workflow_screen`: the Agents panel gets Left and `render_workflow_panel` gets Side.

`app.note_theme` keeps the theme it was given. Cloning a `Theme` per panel each frame costs about what `note_theme` already does.

**Top border of the inline sections.** In `chrome::body_block`, when `panel_borders` is off but `body_bottom_rule` is on, the border set is blank except for `horizontal_bottom: "─"`. The chat body, or whatever is drawn over it (detail view, plan doc, workflow canvas), then keeps a rule over the first section. A footer title on that edge still sits on the line, as it does with borders on. Between sections the rule already survives, because `stacked_block` keeps its bottom rule. With the main panel on, nothing changes: `join_divider` still turns the corners into `├`/`┤`. The sections' sides and bottom keep following the main panel, as the user allowed.

Doing it here, rather than painting a rule from the sections afterwards, avoids writing over the detail view's footer text on that row.

## App API, settings page and command

In `app/appearance.rs`:

- `set_panel_borders(on)` stays and sets every panel. The desktop tests and `/borders` use it.
- New `set_panel_border(panel, on)` sets one panel.

In `app/shell/page.rs`, `RowAction::PanelBorders` becomes `RowAction::PanelBorder(BorderPanel)`. In `app/settings/appearance.rs`, the "Main panels / Border lines" pair becomes a "Panel borders" heading with one `on_off_row` per `BorderPanel::ALL`, and `step_appearance` flips the one picked. The match arm in `app/settings/mod.rs::run_setting` is updated to match.

In `app/slash/appearance.rs`, `/borders [on|off]` keeps setting all panels. A bare `/borders` turns them all off when every panel is on, and all on otherwise. `terminal/appearance.rs::Looks::of` copies `theme.borders`.

## Tests

- **`aura-ui` `appearance/tests.rs`:**
  - The default is every panel on.
  - A mixed choice round-trips through JSON; assert the exact text, including the legacy `panel_borders` mirroring main.
  - A legacy `{"panel_borders":false}` reads as all off; `{}` and corrupt files read as all on.
  - A partial `borders` object fills missing panels with on.
  - Save then load round-trips a mixed choice.
  - `PanelBorders::of`/`with` cover every panel.
- **Widgets theme tests and `choice.rs`:**
  - `for_appearance` and `chosen` carry the per-panel choice.
  - `for_panel` gives each panel its own `panel_borders`.
  - A palette is kept when only borders change.
- **Terminal app tests:**
  - Update `app/appearance.rs`, `tests/appearance_commands.rs` and `settings/tests.rs`. The icon-font row moves from two Downs to five.
  - Add a settings test: each panel row flips only its own panel and reports a change.
- **Renderer, new `renderer/tests/panel_borders_each.rs`, added to `tests/mod.rs`:**
  - With only Left off, the Agents column has no corner glyphs while the Chat and right panels keep theirs. Do the same per panel, using the rects from `app.pane_chrome()` or the panel areas.
  - With a to-do list and a queue shown (`UiCommand::SetTodos`, `SetQueue` with an active agent), check all 16 combinations of the four toggles. The row above the to-do header and the row above the queue header must each still hold a run of `─` across the Chat column.
  - With main on, the joints are still `├`/`┤`.
  - The existing `panel_borders.rs` tests (all off moves nothing; all on looks as before) must still pass unchanged.
- **Desktop:** update the `Appearance` literal and asserts in `crates/surface/aura-desktop/src/shell/appearance.rs`.

## Docs and checks

- Update `docs/theming.md`: the `Appearance` shape, the API table (`set_panel_border`), the "Panel borders" section with per-panel behaviour and the inline-section exception, and the stored-file compatibility.
- Update the "Borders and Panels" bullet in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.
- Update the module docs in `aura-ui/src/appearance/mod.rs`.
- Add `repos/aura-harness/changelog.d/<branch-suffix>.md`.

Run everything from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

`renderer/mod.rs` is at 421 lines and `chrome.rs` at 392, so put any sizeable helper in its own module. Keep every function under 50 lines. No new dependencies, so `hakari` needs nothing.

## Decisions

- **Four toggles, one per bordered top-level panel:** Left, Main, Kernel and Side. Kernel and Side share the right column but are separate bordered panels, so each gets its own row.
- **"Main panel" covers the whole Chat column.** That includes the header bar, the body and anything opened over it, plus the Settings page and the workflow canvas.
- **Inline sections means the plan bar, to-do drawer, bench panel and queue.** They always keep their top rule. Their sides and bottom follow the main panel. The input box simply follows the main panel.
- **`/borders` stays an all-panels command.** Per-panel control lives on the settings page.
- **The legacy `panel_borders` key keeps being written, mirroring the main panel,** so older builds keep reading the file.
