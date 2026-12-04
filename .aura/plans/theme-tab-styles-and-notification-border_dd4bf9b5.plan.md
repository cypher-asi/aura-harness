---
name: Theme tab styles and notification border
overview: Add a saved, live Tab style theme setting (Full, Bottom border, None) that the desktop and terminal tab painters follow, and stop the notice under the right column from drawing border lines when that panel's border is turned off.
created_at: 2026-12-04T06:37:44Z
author: 1e9c7038f4392f8015b9b56ff6c44e11ae7b18645358b6825421fd706752c8f0
model: claude/claude-opus-5-5
machine: aura-rus334-1e9c
todos:
- id: tabstyle-type
  content: Add TabStyle and Appearance.tab_style with serde defaults, exports and aura-ui tests
  status: pending
- id: theme-field
  content: Carry tab_style through Theme (new, day, cyber, for_appearance, chosen) and Looks::of, with tests
  status: pending
- id: settings-row
  content: Add App::set_tab_style, RowAction::TabStyle and the Tab style settings row, with tests
  status: pending
- id: desktop-tabs
  content: Add Palette.tab_style and style-aware TabStrip::tab_box on the desktop, with tests
  status: pending
- id: terminal-tabs
  content: Make terminal tab_style, draw_accent and bar dividers follow the style, with tests
  status: pending
- id: notice-border
  content: Skip the notice's raised rule and box border when its panel's border is off, with a test
  status: pending
- id: fix-literals
  content: Update Appearance literals and row-count tests across crates
  status: pending
- id: checks-ship
  content: Run fmt, clippy, tests and the file-size check, add the changelog fragment, then git_ship
  status: pending
---

# Theme tab styles and notification border

Add a saved, live Tab style theme setting (Full, Bottom border, None) that the desktop and terminal tab painters follow, and stop the notice under the right column from drawing border lines when that panel's border is turned off.

## Todos

- [ ] Add TabStyle and Appearance.tab_style with serde defaults, exports and aura-ui tests
- [ ] Carry tab_style through Theme (new, day, cyber, for_appearance, chosen) and Looks::of, with tests
- [ ] Add App::set_tab_style, RowAction::TabStyle and the Tab style settings row, with tests
- [ ] Add Palette.tab_style and style-aware TabStrip::tab_box on the desktop, with tests
- [ ] Make terminal tab_style, draw_accent and bar dividers follow the style, with tests
- [ ] Skip the notice's raised rule and box border when its panel's border is off, with a test
- [ ] Update Appearance literals and row-count tests across crates
- [ ] Run fmt, clippy, tests and the file-size check, add the changelog fragment, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The user's look lives in `Appearance` (`repos/aura-harness/crates/ui/aura-ui/src/appearance/mod.rs`): mode, per-panel borders and the icon font. It is kept as JSON in `~/.aura/appearance.json` through a serde-defaulted `StoredAppearance`. `Theme::for_appearance` and `Theme::chosen` (`aura-ui-widgets/src/themes/theme.rs`) turn it into a `Theme`. The Settings page (`aura-ui-terminal/src/app/settings/appearance.rs`) is shared by the terminal and the desktop. When it changes, the front end picks up the change, rebuilds the theme and saves it. On the desktop, `Shell::follow_appearance` also rebuilds `Palette::from_theme` (`aura-desktop/src/grid.rs`), so anything that reads the palette changes live.

The desktop always hosts the panel chrome. Every tabbed panel bar draws its tabs through `TabStrip::tab_box` in `aura-desktop/src/chrome/tabs/draw.rs`: a faint outline, plus accent strokes (top, bottom and sides) over the share the swipe covers. The terminal draws its own bars in `aura-ui-terminal/src/renderer/header/draw.rs` and `renderer/tabs/draw.rs`: a box frame with dividers between tabs, and the accent tinting the frame around the shown tab.

The notice under the right column is drawn by `render_band` in `aura-ui-terminal/src/renderer/hud/notice.rs`. It always draws `└──┘` as the raised panel border and calls `render_notice_box` (`aura-ui-widgets/src/components/notice.rs`), which always draws a bordered block. That is why a border shows even when the panel's border is off. The desktop's pixel lift (`paint/notice.rs`) copies the grid's cells, so fixing the grid fixes the desktop too.

## The setting

- Add `appearance/tab_style.rs` to `aura-ui` with `TabStyle { Full (default), Bottom, Borderless }`. Serde names are `full`, `bottom` and `none`, and `#[serde(other)]` on `Full` means a value from a newer build reads as Full without discarding the rest of the file. It also gets `ALL`, `label()` ("Full", "Bottom border", "None") and `next()`/`previous()` for stepping. The variant is called `Borderless` rather than `None` so it can't be confused with `Option::None`.
- Add `pub tab_style: TabStyle` to `Appearance` and to `StoredAppearance`, update both `From` impls and the module docs, and re-export it from `aura_ui` and `aura_ui_terminal`.
- Add `tab_style` to `Theme` (default Full in `Theme::new`, `day.rs` and `cyber.rs`) with `with_tab_style`. Set it in `for_appearance` and `chosen`. Carry it through `Looks::of` in `terminal/appearance.rs`.
- Add `App::set_tab_style` in `app/appearance.rs`, plus `RowAction::TabStyle` and a "Tab style" control row under the Theme heading, right after Mode. Enter, Space or Right steps to the next style and Left to the previous one. The appearance arm of `run_setting` passes the step through.
- Update every `Appearance { .. }` literal in tests (aura-ui, aura-ui-widgets choice and theme tests, aura-ui-terminal, aura-desktop shell) and the two settings tests that count rows down to the border and icon-font rows.

## Drawing the tabs

On the desktop, `Palette` gains `tab_style` from `theme.tab_style`, so the chrome model's pen has it and a change repaints at once. `TabStrip::tab_box` then switches on it:

| Style | Box at rest | Accent over the swipe's share | Shown tab's label |
|---|---|---|---|
| Full | faint outline (today) | top, bottom and sides (today) | content gray |
| Bottom border | faint bottom stroke only | bottom stroke only | content gray |
| None | nothing | nothing | accent |

The hover fill stays in every style. I'll split `accent_strokes` so the bottom-only case reuses its share maths.

In the terminal, `tab_style()` gives the shown tab the accent foreground under None. `draw_accent` takes the style: Full is unchanged, Bottom tints only the frame's bottom row (on a bar too short for a frame it keeps tinting the dividers, so the shown tab still stands out), and None draws no accent. `BarParts::new` drops the dividers between two labelled tabs for Bottom and None. The bar's outer frame stays, because that line is the panel's border and the panel-borders setting already controls it. Buttons such as the `*` scope box keep their outline, since they are buttons, not tabs.

## Notice border

`NoticeBand` records which panel it sits in: `BorderPanel::Side` when the sandbox panel is drawn, otherwise `BorderPanel::Kernel`. `render_band` reads `theme.borders.of(band.panel_kind)`. With that border off, it leaves the raised border row blank instead of drawing `└──┘` and passes `outlined: false` in a new `NoticeBox` field. `render_notice_box` then uses an empty border set: no lines, the same inner area, and the words in the same cells. With the border on, nothing changes.

## Tests

- In `aura-ui` appearance tests: tab style defaults to Full; it round-trips through JSON (update the expected string); a missing field reads as Full; `"none"` and `"bottom"` read back; an unknown value reads as Full with the other fields kept; and `next`/`previous` cycle through all three.
- In `aura-ui-widgets` theme tests: `for_appearance` and `chosen` carry the tab style.
- In the settings tests: the Tab style row steps Full, Bottom border, None and back, and the change is reported for saving.
- In `aura-desktop` `chrome/tabs/tests.rs`: the chrome helper takes a style. Bottom draws accent strokes only on the box's bottom edge, None draws no strokes and inks the shown label in the accent, and Full is unchanged. In `shell/appearance.rs`: a tab-style change in one tab reaches the window palette and every tab.
- In the terminal renderer tests: None paints the shown tab's label in the accent with no tinted frame cells, and Bottom tints only the bottom row (in `renderer/tabs/tests.rs`).
- In `renderer/tests/notifications.rs`: with the side panel's border off (`Theme::cyber().with_borders(..)`), an open notice leaves no line glyphs in the band's rows, and its words sit where they do with borders on.

## Decisions

- The window's top tab bar (`tab_bar/quads.rs`) is left as it is. Its tabs have no border today, only a fill for the front tab and a bottom accent line while an agent is busy, so "bottom border" and "no border" don't describe anything there, and a bottom line would clash with the busy line. Every panel tab bar, and the REPO filter strip, follows the setting.
- There is no slash command for tab style. The Settings row is the way to change it, which keeps it out of the help text other members may be editing.
- The terminal keeps the bar's outer frame lines under Bottom and None, because they belong to the panel border setting.

## Checks and ship

Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh`. No new dependencies, so hakari is not needed. Add `changelog.d/theme-tab-styles-and-notification-border-rus334.md` and ship with `git_ship`.
