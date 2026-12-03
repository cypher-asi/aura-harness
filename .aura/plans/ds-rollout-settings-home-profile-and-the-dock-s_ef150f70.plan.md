---
name: 'DS rollout: Settings, Home, Profile and the dock''s square icon button'
overview: 'Move the Profile and Settings pages onto the shared design-system components: section headings become ListHeading, and account actions become Buttons. Add a square icon-only Button variant and draw the dock with it, with tests in the terminal UI and the desktop.'
created_at: 2026-12-03T08:06:39Z
author: f5e6485f4fb120e05b4480afba015053ada788b6f222f19e4b321c5fcf1fd505
model: claude/claude-opus-5-5
machine: aura-rus287-f5e6
todos:
- id: merge-deps
  content: Merge RUS277's components branch and RUS281's dock branch into this task's branch
  status: pending
- id: square-variant
  content: Add ButtonSize::Square and Button::square (via IconView Small) with unit tests
  status: pending
- id: dock
  content: Draw dock cells as square buttons; front app keeps the accent; terminal dock tests
  status: pending
- id: desktop-test
  content: 'Desktop test: dock icon drawn at IconSize::Small.pixels inside the 2x1 cell, hover lights both cells'
  status: pending
- id: page-headings
  content: Page headings via ListHeading, no blank row, labels at NAME_COLUMN
  status: pending
- id: page-buttons
  content: Account command rows drawn as Small Buttons with button-only hover and hit spot; tests
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE dock section, changelog entry
  status: pending
- id: checks-ship
  content: fmt, tests, clippy, file-size check, then git_ship
  status: pending
---

# DS rollout: Settings, Home, Profile and the dock's square icon button

Move the Profile and Settings pages onto the shared design-system components: section headings become ListHeading, and account actions become Buttons. Add a square icon-only Button variant and draw the dock with it, with tests in the terminal UI and the desktop.

## Todos

- [ ] Merge RUS277's components branch and RUS281's dock branch into this task's branch
- [ ] Add ButtonSize::Square and Button::square (via IconView Small) with unit tests
- [ ] Draw dock cells as square buttons; front app keeps the accent; terminal dock tests
- [ ] Desktop test: dock icon drawn at IconSize::Small.pixels inside the 2x1 cell, hover lights both cells
- [ ] Page headings via ListHeading, no blank row, labels at NAME_COLUMN
- [ ] Account command rows drawn as Small Buttons with button-only hover and hit spot; tests
- [ ] Update design-system.md, STYLEGUIDE dock section, changelog entry
- [ ] fmt, tests, clippy, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Where things stand

The "Settings, Home and Profile" section of the design-system rollout inventory names four places: `renderer/shell/page.rs`, `app/shell/page.rs` (`PageRow`), `app/settings/` and `app/profile.rs`. Page section headings should become `ListHeading` and row actions should become `Button`. COO2 has added `renderer/shell/dock.rs`: each dock icon becomes a square icon-only button. That is an `IconView` Small (`ICON_COLUMNS` by one row) with a Button's hover fill, no side padding, and drawn by the desktop at `IconSize::Small.pixels`.

Neither piece I build on has reached `main` yet:

- `aura/consistent-ui-components-rus277` holds the tokens (`aura_ui::design`), `Button`, `IconView`, `ListHeading` and the inventory in `docs/design-system.md`.
- `aura/dock-icons-no-hover-text-square-2-rus281` makes each dock cell the icon's own 2x1 columns and removes the hover caption.

The two branches merge cleanly with each other (`git merge-tree` reports no conflicts). I will merge both into this task's branch, `aura/ds-rollout-settings-home-profile-rus287`. It is already dedicated to this task, it is clean, and it was made from `main`, so I won't start a new branch. My branch can only land after or together with theirs, and the report will say so.

Home has no page of its own. Its panels are covered by the other inventory sections, so nothing in Home changes here.

## The square icon-only button

The button is a new size, not a new component, and it only adds to the shared code:

- In `crates/ui/aura-ui/src/design.rs`, add `ButtonSize::Square`, documented as an icon alone: `IconSize::Small`, no padding, `ICON_COLUMNS` by one row, which is square on the grid. `padding()` returns 0 for it. The doc says the desktop draws it at `IconSize::Small.pixels`. Nothing else matches on `ButtonSize` exhaustively; only `padding()` gets a new arm.
- In `crates/ui/aura-ui-widgets/src/components/button.rs`, add `Button::square(icon)`. When the size is `Square` and the content is `ButtonContent::Icon`, `text(hosted)` returns `IconView::new(icon, IconSize::Small, _).text(hosted)` and `width()` returns `ICON_COLUMNS`. The output is the glyph, or the hosted private-use character, then the blank cell the desktop draws across, so the drawn and hosted forms are always two columns. Rest, hover and done styles are the usual Button styles. Any other content at `Square` simply gets no padding.
- Unit tests in `button.rs`:
  - Every `Icon` as a square button is `ICON_COLUMNS` wide, both drawn and hosted.
  - The hosted text starts with the private-use character and ends in a blank.
  - The square button has no padding on either side, where Small and Large do.
  - The square button lights with `button_hover` (the hover fill).
- `design.rs` test: `ButtonSize::Square.padding()` is 0.

## The dock uses it

In `renderer/shell/dock.rs` (after RUS281's change):

- `CELL_WIDTH` comes from `ICON_COLUMNS`, with a test asserting `Button::square(..).width()` equals it.
- Each cell draws `Button::square(icon).with_hover(hovered)`. Its text is written across the whole cell and its style fills the cell. The app in front keeps the accent: its style is patched with `fg(success)`, so it stays in the accent under the pointer too. A cell at rest is muted with no fill, and a hovered one takes `button_hover`, the item gray on `surface_hover`.
- `cell_text` is replaced by the button. An app with no icon falls back to a `Square` label button holding its initial, centred in `ICON_COLUMNS`.
- Update the module doc and the `DockCell` doc in `app/shell/dock.rs` so they describe the square button.

Tests:

- **Terminal, `renderer/tests/dock_lane.rs`:** the hovered cell's two columns carry the `button_hover` style (fill and foreground), the columns next to it don't, and no padding column is drawn around the icon. The front app stays in the accent while hovered.
- **Desktop, `surface/aura-desktop/src/shell/pointer/tests/dock.rs`, following `attach_button.rs`:** for each dock cell, the shown row holds `Icon::hosted()` then a blank. The frame's mask quads in the cell are ink. All of that ink lies inside a square of `IconSize::Small.pixels(cell)` centred on the cell's two columns, allowing the one-pixel nudge. Hovering lights both cells.

## Profile and Settings pages

In `app/shell/page.rs`:

- `PageRow::heading` keeps its label as written. `ListHeading` draws the capitals.
- Add `RowAction::is_command()`, true for `SignIn`, `SignOut` and `AccountDetails`. These rows do something once, unlike setting rows, which step a value.

In `renderer/shell/page.rs`:

- **Headings** are `ListHeading::plain(label).title(width, theme)`, written with `set_line` across the body. That gives one row, `heading_text` (`list_secondary`), and the label at `NAME_COLUMN`. The blank row before each heading goes, per the design system's "no blank row after a section's content" decision. `lines()` then shrinks to one line per row, so I fold it away.
- **Labels and values** move from `PAD_SIDE` to `NAME_COLUMN`, so they line up with the headings as item names do. The right side keeps `PAD_SIDE`.
- **Command rows** draw their label as `Button::new(ButtonContent::Label(..), ButtonSize::Small)`, placed one column left so the label text still starts at `NAME_COLUMN`. The row's description stays in the value column. The row's hit spot is the button's columns, and hovering lights only the button. When the row is picked from the keyboard, the whole row still fills with `selection` / `on_selection`, as every picked row does.
- **Setting and info rows** keep their current label/value styles and their whole-row hover.
- `render` is split into small steps (`draw_heading`, `draw_command`, `draw_row`) to stay under 50 lines a function. The file stays well under 500 lines.

Tests in `page.rs`:

- A heading is one row with no blank above it, in capitals, `list_secondary`, starting at `NAME_COLUMN`, and a row's label starts at the same column.
- Sign out draws as a Small button whose text starts at `NAME_COLUMN`. Hovering lights only the button's columns, and its spot is those columns.
- The existing scroll and picked-fill test keeps passing.

Any app or settings tests that assumed the uppercased label or the blank lines get updated.

## Docs and changelog

- In `docs/design-system.md`, add `ButtonSize::Square` to the tokens table and to the Button entry under Components. Remove the "Settings, Home and Profile" inventory items, which are now done, and note that Home has no page of its own.
- Update the dock part of `crates/ui/aura-ui-terminal/STYLEGUIDE.md` where it describes the cell's look.
- Write `repos/aura-harness/changelog.d/ds-rollout-settings-home-profile-rus287.md` covering the page headings, the account action buttons and the dock's square buttons.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal`
- `cargo test -p aura-desktop dock`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

## What could go wrong

- **RUS277 or RUS281 change their branches before landing.** I would then pull `main` and resolve on my branch.
- **Pages look tighter without the blank row before headings.** That follows the design system's decision; if it reads badly it is a one-line change, and the report will flag it to COO2.
