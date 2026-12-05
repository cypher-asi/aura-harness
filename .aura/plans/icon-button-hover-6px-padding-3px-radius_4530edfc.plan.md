---
name: 'Icon button hover: 6px padding, 3px radius'
overview: 'Grow the design system''s one icon-button square from 23 px to 28 px at the default font, which gives 6 px of hover fill around the 16 px icon instead of 3.5 px. Round that fill''s corners to 3 px everywhere an icon button is drawn: grid rows, panel bars and the window title bar.'
created_at: 2026-12-04T15:27:48Z
author: ab075512fb54a0f06a1776c265061ad5361f1b90bbf5d9ccaf5ac62f2a6fc1fd
model: claude/claude-opus-5-5
machine: aura-rus357-ab07
todos:
- id: token
  content: 'design.rs: icon_button_side 28px at 18px cells, ICON_BUTTON_RADIUS = 3, docs + tests'
  status: pending
- id: grid
  content: 'paint/brush/buttons.rs: rounded lit square; update tests (SIDE 28, radius, neighbour ink)'
  status: pending
- id: chrome
  content: chrome/quads.rs icon_box rounded; tests for radius and boxes inside bar without overlap
  status: pending
- id: titlebar
  content: 'tab_bar/quads.rs: rounded hover fill for icon boxes, tabs stay square; test'
  status: pending
- id: spacing
  content: Check heading actions/list rows; add gap in ListHeading only if neighbour test fails
  status: pending
- id: docs
  content: Update module docs/STYLEGUIDE wording and add changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report queue entry id and padding per size
  status: pending
---

# Icon button hover: 6px padding, 3px radius

Grow the design system's one icon-button square from 23 px to 28 px at the default font, which gives 6 px of hover fill around the 16 px icon instead of 3.5 px. Round that fill's corners to 3 px everywhere an icon button is drawn: grid rows, panel bars and the window title bar.

## Todos

- [ ] design.rs: icon_button_side 28px at 18px cells, ICON_BUTTON_RADIUS = 3, docs + tests
- [ ] paint/brush/buttons.rs: rounded lit square; update tests (SIDE 28, radius, neighbour ink)
- [ ] chrome/quads.rs icon_box rounded; tests for radius and boxes inside bar without overlap
- [ ] tab_bar/quads.rs: rounded hover fill for icon boxes, tabs stay square; test
- [ ] Check heading actions/list rows; add gap in ListHeading only if neighbour test fails
- [ ] Update module docs/STYLEGUIDE wording and add changelog.d entry
- [ ] fmt, clippy -D warnings, tests, check_file_size.sh
- [ ] git_ship and report queue entry id and padding per size

<!-- end of generated header: edit below -->

## How icon buttons are drawn today

Since q968 every icon button in the desktop app uses one square, `aura_ui::design::icon_button_side(cell_h)`. It is `cell_h * 1.25` rounded, so 23 px at the default 14 px font (18 px cells). The icon inside is always 16 px (`boxed_size`), which leaves 3.5 px of fill on each side. Three painters use that square:

- `aura-desktop/src/paint/brush/buttons.rs` draws every marked icon-only `Button` in the grid: row and heading buttons (`ButtonSize::Small`), `Large`, and the dock's `Square`. They all get the same square, centred on the button's cells and the row, and filled with a plain `fill` while lit.
- `aura-desktop/src/chrome/quads.rs::icon_box` draws the panel bars' close, expand and `*` boxes and the icon tabs. Their size comes from `chrome/layout.rs::row`, which is `icon_button_side(..).min(rect.height - 4)`.
- `aura-desktop/src/tab_bar.rs::box_height` sizes the window title bar's boxes: `+`, the hamburger, minimize/maximize/close and power. `tab_bar/quads.rs::hover_fill` fills them. The title bar's height is `pad + box_height`.

Small icons (row and dock buttons) and big ones (bar and title-bar boxes) already share this square. So changing the one token changes every size, and the q968 consistency stays.

## The change

- **Size.** `icon_button_side` becomes `(cell_h * 14.0 / 9.0).round()`: 28 px at 18 px cells, 42 px at 27, 56 px at 36. The icon stays 16 px at the default font because `boxed_size` caps it at `16 * line`. That gives **6 px of padding on every side for every size**: small row and heading buttons, `Large`, the dock's `Square`, panel-bar boxes and title-bar boxes. Update the doc comment and the tests in `aura-ui/src/design.rs` to match (28 and 56, icon still 16).
- **Radius.** Add `pub const ICON_BUTTON_RADIUS: u8 = 3;` to `design.rs`, documented as the corner radius of every icon button's fill. Use the existing `scene::fill_round` with it in three places:
  - `buttons.rs::Brush::icon_button`, for the lit square.
  - `chrome/quads.rs::icon_box`, for the hover fill.
  - The title bar's icon boxes (`+`, hamburger, window controls, power). `hover_fill` gets a radius argument. The numbered tabs keep square fills so they still match the square fill of the front tab.
- **Docs.** Update the module docs in `buttons.rs`, `chrome/mod.rs`, `tab_bar.rs` and `aura-ui-widgets/.../button.rs` where they describe the square. They should say it has rounded corners and give the new size. Fix the STYLEGUIDE.md line only if it states a pixel size.

## Checking tight spots

These are the places the coordinator named, measured with the new 28 px square:

- **Panel headers (chrome bars).** A bar is two rows (36 px). With 28 px boxes it keeps a 4 px margin above and below. Labelled tabs and the PLAN box share the row height, so they grow with the boxes and the row stays even. `Row::square` already needs room for four boxes, so a narrow bar drops boxes instead of overlapping. I will add a chrome test: every box in a bar lies inside the bar rect, and no two boxes overlap.
- **Title bar.** It grows by 5 px. Grid layout reads `tab_bar::height`, so rows adapt. Boxes keep the same gap, so they stay disjoint. Existing `tab_bar/tests.rs` covers the bottom edge.
- **Todo/queue heading buttons and list rows.** Heading actions are adjacent 3-column small buttons (25.2 px). The 28 px fill reaches 1.4 px into the next button's blank padding but stays more than 3 px clear of that button's icon. Only one button is lit at a time. I will add a paint test for two adjacent lit/rest small buttons: the lit fill must not reach the neighbour's icon ink. If it does, I will add a one-column gap between icon actions in `ListHeading::action_columns` and update its tests. The QUEUE head row is a 27 px list row, so the square sits within half a pixel of it. In plain 18 px rows the square reaches 5 px into the rows above and below, which clears their border lines (drawn through the cell middle). The fill sits in the `under` layer, so text around it stays on top.

## Tests to update and add

- `paint/brush/buttons/tests.rs`: `SIDE` becomes 28. Assert `square.radius == ICON_BUTTON_RADIUS` in the lit-button tests. Add the adjacent-buttons ink test.
- `chrome/tests/icon_buttons.rs`: the side is 28. The hover fill test also checks the radius. Add the inside-the-bar, no-overlap test.
- `tab_bar/tests.rs`: add a check that a hovered icon box's fill is rounded and a hovered tab's fill is not.
- `chrome/tests/mod.rs` uses a literal 23x23 fixture rect. It is only a fixture, so it changes only if it fails.

## Ship

The build runs from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-desktop -p aura-ui-widgets -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`

Changelog: `repos/aura-harness/changelog.d/icon-hover-more-padding-3px-radius-rus357.md`. Then `git_ship`, pulling main and resolving conflicts with the parallel todo-queue hover fix and agent-link hover work if the queue warns.
