---
name: Header button gap and text-button hover
overview: Add a one-column BUTTON_GAP design token that ListHeading puts between neighbouring buttons, so every drawer and list header spaces its buttons the same way. Then mark text buttons the way icon buttons are already marked, so the desktop gives their hover fill the same rounded, icon_button_side-tall shape.
created_at: 2026-12-04T17:49:20Z
author: 9e1b7e2cc2a239cf07d0a5c87d6fde017d06040da6f8637656ddc23a46c86d5c
model: claude/claude-opus-5-5
machine: aura-rus370-9e1b
todos:
- id: token
  content: Add BUTTON_GAP token to aura_ui::design and switch components/info to it
  status: pending
- id: heading-gap
  content: 'ListHeading: gap between actions (and before copy button), actions_width(); list_drawer room_after_detail uses it'
  status: pending
- id: text-mark
  content: 'Button: text-button mark, text_button_mark(), rename clear_icon_button_marks to clear_button_marks and update callers'
  status: pending
- id: desktop-fill
  content: 'Desktop brush: find text buttons, paint rounded icon_button_side-tall hover fill before glyphs'
  status: pending
- id: tests
  content: Update/add tests in button, list_heading, list_drawer, queue_panel, desktop buttons; fix fallout
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE, drawer module diagrams; add changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, tests, file-size script; git_ship
  status: pending
---

# Header button gap and text-button hover

Add a one-column BUTTON_GAP design token that ListHeading puts between neighbouring buttons, so every drawer and list header spaces its buttons the same way. Then mark text buttons the way icon buttons are already marked, so the desktop gives their hover fill the same rounded, icon_button_side-tall shape.

## Todos

- [ ] Add BUTTON_GAP token to aura_ui::design and switch components/info to it
- [ ] ListHeading: gap between actions (and before copy button), actions_width(); list_drawer room_after_detail uses it
- [ ] Button: text-button mark, text_button_mark(), rename clear_icon_button_marks to clear_button_marks and update callers
- [ ] Desktop brush: find text buttons, paint rounded icon_button_side-tall hover fill before glyphs
- [ ] Update/add tests in button, list_heading, list_drawer, queue_panel, desktop buttons; fix fallout
- [ ] Update design-system.md, STYLEGUIDE, drawer module diagrams; add changelog fragment
- [ ] Run fmt, clippy -D warnings, tests, file-size script; git_ship

<!-- end of generated header: edit below -->

## What is wrong today

The header in the screenshot is a list drawer header, `renderer/list_drawer` (the to-do drawer and the queued-messages panel). It is a foldable `ListHeading` with its buttons passed in through `with_actions`. `ListHeading::action_columns` and `ListHeading::title` (`crates/ui/aura-ui-widgets/src/components/list_heading.rs`) put those buttons right next to each other, with no blank between them. In cells, a small icon button is 3 columns (about 25 px at the default font). The desktop paints each one as the 28 px `icon_button_side` square (`crates/surface/aura-desktop/src/paint/brush/buttons.rs`), centred on its cells. So two neighbouring squares overlap by about 3 px, and the icons look crammed together.

Only icon-only buttons are marked for the desktop. `Button::mark` sets an underline colour that `icon_button_mark` decodes. A text button such as `+3 more` or `less` has no mark, so the desktop paints its hover as plain cell backgrounds. That makes it one cell tall (18 px) with square corners, while the icon beside it gets a 28 px square with corners rounded to `ICON_BUTTON_RADIUS`.

The design system already spaces buttons one way: `Info::buttons` puts one blank column between two buttons, past each one's padding (`BUTTON_GAP` in `components/info/mod.rs`). That column is the standard this plan adopts.

## Part 1: one gap between neighbouring buttons

- Add `pub const BUTTON_GAP: usize = 1` to `crates/ui/aura-ui/src/design.rs`. Its doc says it is the blank between two buttons that sit side by side, past each one's padding. Add a row for it to the token table in `docs/design-system.md`.
- Switch `components/info` to the token. Drop the local `&str` const and use `" ".repeat(BUTTON_GAP)` and `BUTTON_GAP` in `info/layout.rs`, so the output stays the same.
- In `ListHeading`:
  - `action_columns` leaves `BUTTON_GAP` before each action except the first. It also leaves the gap before the copy button when the heading has one.
  - `title` pushes the same blank spans, in the heading's fill, between the actions it draws.
  - A new `actions_width()` method returns the columns the actions take, gaps included.
  - Update the module doc to match.
- `list_drawer::Header::room_after_detail` uses `heading.actions_width()` in place of its own sum, so the to-do drawer still cuts its detail at the right column. `HeaderCells` already come from `action_columns`, so hit areas and clicks move with the buttons with no other change.

At the default font, icon squares then sit about 5.6 px apart instead of overlapping. In a terminal the row reads `+4 more   ⤢   —` with a blank between neighbouring hover fills.

## Part 2: text buttons hover like icon buttons

In the widgets crate (`components/button.rs`):

- A button with words gets its own mark, `Color::Rgb(offset, TEXT_MARK_GREEN, width)` with green 3, through `Button::mark`. Offset is the column of its first glyph (the existing `glyph_offset`) and width is `Button::width()`, each at most 255. No other mark uses green 3: the content, icon and shimmer marks use green 1, and icon buttons use green 2.
- Add `pub fn text_button_mark(cell) -> Option<(u16, u16)>`.
- Rename `clear_icon_button_marks` to `clear_button_marks`, which clears both kinds of mark. Update the export in `components/mod.rs`, the call in `aura-ui-terminal/src/renderer/mod.rs`, and the tests that use it, so a terminal still shows the plain cells.
- `Button::style` and `Button::marked` carry the new mark the same way, so every caller gets it.

In the desktop (`paint/brush/buttons.rs` and `paint/brush/mod.rs`):

- Add a `TextButton { columns, around }` type and a `find_text` function, built like `find` and `button_at`. Each text button is found by its first glyph, and every one of its cells must carry the same mark. In `around`, a cell counts as plain when it carries neither kind of mark.
- `hidden` gives a text button's cells the fill around them but keeps their glyphs.
- A new `Brush::text_button` paints the hover fill only while the button is lit, with `fill_round` and `ICON_BUTTON_RADIUS`. Its height is `button_side` and it is centred on the row, exactly as the icon square is. Across, it covers the button's cells and reaches past each side as far as a small icon button's square reaches past its three cells, `((side - 3 * cell_w) / 2).max(0)`. That way every fill in a mixed row has the same gap.
- In `Brush::piece`, paint all background runs first, then the text-button fills, then the cells' glyphs. Icon glyphs and shapes are drawn into `out.under`, so the fill has to go in before them or it would cover a labelled button's icon (for example `⧉ Copy`). Text buttons inside a prose flow are dropped, as icon buttons are.

This applies to every text button the grid draws: drawer `+N more` and `less`, QUEUE and HOST actions, labelled copy buttons and `→ Send Now`. That matches "everywhere they appear".

## Tests

- `aura-ui`: `BUTTON_GAP` is 1.
- `components/button/tests.rs`: update `buttons_with_words_carry_no_mark_and_a_lone_mark_does` and `the_mark_leaves_the_buttons_colors_alone`. Text buttons now carry a text mark, never an icon mark. Add a table test that the text mark decodes to the button's width and its first glyph's column for a label, an icon-and-label button and a centred `less`. The clear test checks both kinds.
- `components/list_heading/tests.rs`: `action_columns(50)` becomes `[36..45, 46..49]`, the row ends `" +4 more   —  "`, and one more test covers the gap before a copy button. The file stays under 500 lines.
- `renderer/list_drawer/tests.rs`: the expected strings get the gap, and `room_after_detail` is 40 - 28.
- `renderer/queue_panel/tests/mod.rs:123`: `"+2 more   —"`.
- Desktop `paint/brush/buttons/tests.rs`:
  - A lit `Label` button paints one solid quad that is `SIDE` tall with `ICON_BUTTON_RADIUS`, centred on the row (also at a 30 px row), with its text still drawn.
  - A resting one paints no fill.
  - A row holding `+3 more` and two icon buttons at `BUTTON_GAP`, lit one at a time, gives the same gap between neighbouring fills to within 1 px.
- Fix any other test that pinned the old columns or the unmarked text-button style. Likely places are the desktop `shell/pointer/tests` (to-do and queue show-less, fold motion) and terminal tests that compare whole span styles.

## Docs and changelog

- `docs/design-system.md`: add the `BUTTON_GAP` row. Extend the `ICON_BUTTON_RADIUS` and `icon_button_side` rows and the `Button` component entry to cover text buttons. Add a Decisions bullet saying that buttons side by side in a heading leave `BUTTON_GAP` between them, and that a text button's desktop hover is the icon square's height and radius. Reword the decision "Grid footprints in columns do not change" so headings are the exception.
- The module docs and `text` diagrams in `list_drawer/mod.rs`, `queue_panel/mod.rs` and `todo_drawer/mod.rs` show the gap. The STYLEGUIDE list-drawers paragraph mentions it.
- Add a fragment `repos/aura-harness/changelog.d/<branch last segment>.md` with a `##### Fixed` entry.

## What could go wrong

- RUS367 is editing the to-do drawer and queue panel headers and tests. My changes in those files are limited to a doc diagram and one expected string, so any merge conflict should be small. The merge queue will flag it.
- The underline slot holds only one mark. A text button drawn on a fill that carried `CONTENT_MARK` would lose the content face. No current caller passes such a fill: the heading fill is background-only, and the others pass `Style::default()` or a base without a mark. Tests would catch a change in face.
- The 28 px fill is taller than an 18 px grid row, as icon squares already are, so it overhangs the rows above and below in the same way.

## Checks

From `repos/aura-harness`, run:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`.
