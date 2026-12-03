---
name: 'Carbon icon follow-ups: archive button, fold chevron, submenu mark, terminal icon font'
overview: Finish the Carbon icon follow-ups in aura-harness. The desktop draws Carbon's archive on the agent rows' archive button and Carbon chevrons for the shared foldable heading and the menu's submenu mark, and the fold turn still animates. A terminal can opt in to Carbon glyphs through a new appearance setting, which is off by default. No terminal glyph changes.
created_at: 2026-12-02T22:36:20Z
author: 8a4db86b9721713a4dd10a6bd9405386c745bba7c8c2b26abad40fed25b70532
model: claude/claude-opus-5-5
machine: aura-rus249-8a4d
todos:
- id: icons
  content: Add Icon::FoldClosed/FoldOpen/Submenu, update generator, regenerate carbon.rs, NOTICE.md, icon tests
  status: pending
- id: widgets
  content: 'Widgets: ListHeading icons flag, menu (selected, icons), AgentButton::drawn + tree_row hosted buttons; drop RUS235 constants'
  status: pending
- id: terminal-flag
  content: 'Terminal: ListItem.icons, ListView::with_icons in Body::draw_rows, sections/queue headings, menu callers'
  status: pending
- id: desktop-turn
  content: 'Desktop: ChevronFace, fold_arrow, Carbon-turn range drawn rotated, turn.rs/fold.rs use them'
  status: pending
- id: icon-font
  content: Appearance.icon_font, App::host_icons/icon honor it, Settings > Appearance row, literal fixes
  status: pending
- id: tests
  content: 'Tests: hosted_icons twins (headings, members, archive button, submenu), widget, settings, desktop shapes + turn, snapshot strings'
  status: pending
- id: docs
  content: STYLEGUIDE.md, icon-shortlist.md, changelog.d entry
  status: pending
- id: ship
  content: Tell RUS246, merge main, run fmt/clippy/tests/check_file_size, git_ship
  status: pending
---

# Carbon icon follow-ups: archive button, fold chevron, submenu mark, terminal icon font

Finish the Carbon icon follow-ups in aura-harness. The desktop draws Carbon's archive on the agent rows' archive button and Carbon chevrons for the shared foldable heading and the menu's submenu mark, and the fold turn still animates. A terminal can opt in to Carbon glyphs through a new appearance setting, which is off by default. No terminal glyph changes.

## Todos

- [ ] Add Icon::FoldClosed/FoldOpen/Submenu, update generator, regenerate carbon.rs, NOTICE.md, icon tests
- [ ] Widgets: ListHeading icons flag, menu (selected, icons), AgentButton::drawn + tree_row hosted buttons; drop RUS235 constants
- [ ] Terminal: ListItem.icons, ListView::with_icons in Body::draw_rows, sections/queue headings, menu callers
- [ ] Desktop: ChevronFace, fold_arrow, Carbon-turn range drawn rotated, turn.rs/fold.rs use them
- [ ] Appearance.icon_font, App::host_icons/icon honor it, Settings > Appearance row, literal fixes
- [ ] Tests: hosted_icons twins (headings, members, archive button, submenu), widget, settings, desktop shapes + turn, snapshot strings
- [ ] STYLEGUIDE.md, icon-shortlist.md, changelog.d entry
- [ ] Tell RUS246, merge main, run fmt/clippy/tests/check_file_size, git_ship

<!-- end of generated header: edit below -->

## Where things stand

`aura_ui::icon::Icon` has 28 icons. Each one has a plain terminal glyph (`fallback`) and a private-use codepoint from U+10F000 (`hosted`). The desktop calls `App::set_host_icons(true)`, so every `app.icon(..)` writes the codepoint, and `aura-desktop/src/shapes/icon.rs` fills Carbon's outline across that cell and the blank cell after it.

Three places still use hard-coded glyphs:
- The agent row's archive button is `AGENT_ARCHIVE_GLYPH` (`✕`) in `aura-ui-widgets/src/components/agent_row.rs`. The desktop sketches it as a shape.
- RUS235's shared heading uses `CHEVRON_OPEN` / `CHEVRON_FOLDED` (`▾` / `▸`) in `components/list_heading.rs`. That heading draws the section headings, CHANNELS groups, MEMBERS ACTIVE/ARCHIVED, the INFO sections, TASKS and every day heading through `renderer/day_heading.rs`.
- The menu uses `SUBMENU_MARK` (`›`) in `components/menu/mod.rs`.

On the desktop, a click that flips `▸`/`▾` turns a sketched chevron over 150 ms (`shell/pointer/turn.rs`). Each frame writes a character from U+10FE00 + degrees/2 into the cell (`shapes::chevron`).

Side panels reach the desktop as views (`view::ListView` inside `PaneView`), and `PaneView::draw` redraws them with no `App`. So any hosted flag a row needs has to live in the row's data.

## New icons (aura-ui)

The new icons go at the end of `Icon::ALL`, so no existing codepoint moves. That matters once a terminal font maps these codepoints.
- `Icon::FoldClosed`: Carbon `chevron--right`, fallback `▸`, U+10F01C.
- `Icon::FoldOpen`: Carbon `chevron--down`, fallback `▾`, U+10F01D.
- `Icon::Submenu`: Carbon `chevron--right`, fallback `›`, U+10F01E.

All three fallbacks are one column wide, so `hosted` is the bare codepoint and the glyph is drawn into the blank cell that already follows it.

In `scripts/gen_carbon_icons.mjs`, the list becomes Carbon icons in order of first use. A Carbon icon used by two variants is listed once, so `FoldClosed` and `Submenu` share `carbon::CHEVRON_RIGHT`. Add `CHEVRON_RIGHT` and `CHEVRON_DOWN`, run `node repos/aura-harness/scripts/gen_carbon_icons.mjs` (jsDelivr can be reached from here), and check that the existing constants in `icon/carbon.rs` are byte-for-byte unchanged.

Update `fallback`, `hosted`, `carbon_name`, `data` and the module doc. The doc should say that new icons are appended and that U+10FD00 is the desktop's turning-chevron range. Add `chevron--right` and `chevron--down` to `assets/carbon/NOTICE.md`. In `icon/tests.rs`, tighten the range assertion to `< 0x10_FD00`.

## 1. Archive button on the desktop agent rows

- Add `AgentButton::drawn(self, icons: bool) -> String`. When `icons` is false it returns `" ✕"` as today. When true it returns a space and then `Icon::Archive.hosted().trim_end()`. Using the bare codepoint, without the space `hosted` pads it with, keeps the button one column wide. The cell after the button is always blank: the cloud column or the time cell starts with a space. `glyph()` and `label()` keep the plain glyph, so `agent_button_offset` and `agent_button_at` (hit-testing) don't change.
- Pass the flag through the widget rows. `tree_row`'s `buttons: &[(AgentButton, Color)]` becomes `(buttons, icons): (&[(AgentButton, Color)], bool)`, carried through `indented_row` into `end_spans`. `list_row_ending` passes `(&[], false)`. Update the two `tree_row` calls in `renderer/tests/agent_codes.rs`.
- `ListItem` (`aura-ui-terminal/src/view/item.rs`) gets `pub icons: bool`, false in `ListItem::new`. `name_line` hands it to `tree_row`.

## 2. Fold chevron and submenu mark

**Widgets.** Remove `CHEVRON_OPEN`, `CHEVRON_FOLDED` and `SUBMENU_MARK`, along with the re-export in `components/mod.rs`.
- `ListHeading` gets `pub icons: bool` and `with_icons(bool)`. Its private `chevron(open, icons, theme)` writes `Icon::FoldOpen` or `Icon::FoldClosed` through `.glyph(icons)`, both in `title` and in `edit_row`.
- `menu_lines` and `render_menu` take `(selected, icons): (usize, bool)` and write `Icon::Submenu.glyph(icons)` where `›` was. `MenuRow::width` stays the same.
- Update the docs in both modules.

**Getting the flag to rows (terminal renderer).** Add `ListView::with_icons(self, icons)`, which sets `icons` on every `ListRow::Heading`, every `ListRow::Item` and the pinned item. `Body::draw_rows` in `renderer/chrome.rs` calls it with `app.host_icons()` before it draws and hands the view over. Every list drawn through `draw_list`/`draw_rows` then follows the app: CHANNELS, MEMBERS and its ARCHIVED days, INFO, TASKS, HISTORY, PROJECTS' buttons, and RUS246's ARCHIVE days once they land. No call site has to remember the flag, and `PaneView::draw` on the desktop draws the same cells.

Two places draw headings straight into the buffer and need the flag passed by hand:
- `agents/sections.rs::section_heading` takes `(hovered, icons)`.
- `channel_queue/list.rs` calls `day_heading(..).with_icons(ctx.look.icons)`, or `app.host_icons()`.

The two menu callers, `renderer/context_menu.rs` and `modals/power.rs`, pass `app.host_icons()`. After merging main, grep for `ListHeading::foldable` and `day_heading(` to make sure nothing escapes the flag.

**Desktop turn animation** (`aura-desktop/src/shapes`, `shell/pointer`; nothing under `chat/`). Carbon's `chevron--down` is exactly `chevron--right` turned 90° about (16, 16), so a turning Carbon chevron is `FoldClosed`'s segments rotated, and it starts and ends on the real icons with no jump.
- In `shapes/mod.rs`, add `ChevronFace { Sketched, Carbon }` and `pub fn chevron_in(face, degrees) -> char`. Sketched keeps U+10FE00 and today's behavior. Carbon uses a new range, U+10FD00 + degrees/2 (0..=45).
- In the same file, add `pub(crate) fn fold_arrow(symbol) -> Option<(bool, ChevronFace)>`. It recognizes `▸`/`▾` and the `FoldClosed`/`FoldOpen` codepoints.
- In the same file, add `pub(crate) fn is_chevron(c)`, which covers both faces at any angle.
- In `shapes/icon.rs`, `draw_char` also draws the Carbon-turn range. It turns `Icon::FoldClosed.segments()` by the angle about the grid's center and stamps them across the two cells, keyed by the character. `icon_in` shares a helper that stamps a segment list.
- In `turn.rs`, `arrow()` goes in favor of `shapes::fold_arrow`. `Turn` records the face of the arrow it flipped and writes `chevron_in(face, degrees)` each frame. Split the drawing into its own fn to stay under 50 lines. The timing, easing and list fold are unchanged.
- In `fold.rs`, `arrow_of` and `chevron` use the shared functions. This is a net reduction; the file is at 455 lines.

## 3. Terminal opt-in icon font

- `aura_ui::Appearance` gets `pub icon_font: bool` with serde default false and JSON key `icon_font`. A terminal whose font draws Carbon at the icons' codepoints writes `Icon::hosted` in place of the plain glyphs. The setting is saved in `~/.aura/appearance.json` beside day/night and borders, and older files still read.
- Fix the struct literals:
  - `aura-ui` tests, including the serialized-text expectation.
  - `aura-ui-terminal`: `app/appearance.rs` tests, `app/tests/appearance_commands.rs`, and `terminal/appearance.rs` (`Looks::of` uses `..Appearance::default()`).
  - `aura-ui-widgets`: `themes/choice.rs` and `themes/theme/tests.rs`.
  - `aura-desktop`: `shell/appearance.rs`.
- `App::host_icons()` and `App::icon()` return `host.icons || appearance.icon_font`, so every renderer follows the setting.
- Add `App::set_icon_font(bool)`, which goes through `set_appearance` so the front end saves it.
- Settings › Appearance gets an "Icons" heading with an on/off row, "Carbon icon font" (`RowAction::IconFont`), handled in `step_appearance`. The row is hidden when the front end hosts icons (the desktop). Update the area table in `settings/mod.rs`.
- Off by default, so terminals look exactly as they do today.

## Tests

**Terminal, in `renderer/tests/hosted_icons.rs`.** Rendering twin screens, plain and hosted, shows each new icon in the cell of its terminal glyph and every other cell unchanged. `icons_in_place` learns stand-ins (`Archive` in place of `✕`).
- Default screen: the section headings give `FoldOpen` and `FoldClosed`.
- A channel's MEMBERS headings give fold icons.
- A hovered agent row's archive button gives `Archive` where `✕` was.
- A context menu with a submenu (a channel's "Move to group", or an integration's Settings) gives `Submenu` where `›` was.

**Widgets.**
- `ListHeading` with icons matches the plain line except for the chevron cell.
- `menu_lines` with icons has the same widths, with the mark replaced.
- `tree_row` with hosted buttons has the same width, with only the button cell changed.

**Settings and appearance.**
- The new row flips `icon_font`, reports an appearance change, and makes `app.icon(..)` hosted.
- The row is hidden while host icons are on.
- `Appearance` reads `icon_font` and defaults it to false.

**Desktop.**
- In `shapes`, `fold_arrow` and `chevron_in` round-trip for both faces.
- Carbon turned 90° equals `FoldOpen`'s segments.
- Every Carbon-turn character inks inside its two cells.
- A pointer test clicks a heading's hosted chevron (channel INFO's CHANNEL, or a QUEUE day). It checks Carbon-turn characters at 0 ms and 50 ms, `FoldClosed` at the end, and that frames stop, mirroring the agent chevron test.
- Update `snapshot/panel_docs.rs`, `snapshot/panel_rest.rs` and `router/tests/selection.rs`, which look for `▸  CHANNEL`, `▾  MONDAY` and `▾  CLIENTS`, to look for the hosted codepoints.

## Docs, coordination and shipping

- `STYLEGUIDE.md`: Interactive Elements (heading chevron, `›` mark), the projects row's archive button (around line 189), the desktop fold-arrow paragraph (Carbon chevron turning the same 150 ms), and a note on the icon font setting.
- `NOTICE.md` and `docs/icon-shortlist.md` (icon list, the chevron paragraph, appending codepoints).
- `repos/aura-harness/changelog.d/carbon-icon-follow-ups-rus249.md`.
- Before shipping, message RUS246 that `ListHeading` gains `icons` and the ARCHIVE day headings pick it up through `Body::draw_rows` with nothing for them to add. Merge `origin/main` (their branch touches `list_heading.rs`, `day_heading.rs`, `agents/archive.rs` and `agents/projects.rs`), then rerun the checks.

From `repos/aura-harness`, run:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`. Terminal glyphs that change: none.
