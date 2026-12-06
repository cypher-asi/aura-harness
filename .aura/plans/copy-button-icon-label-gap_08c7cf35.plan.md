---
name: Copy button icon-label gap
overview: Give every icon+label Button (the labelled Copy button first) the same spacing a list row uses, the icon's two-column ICON_COLUMNS followed by ICON_GAP, so the desktop's two-cell icon no longer touches its label and the terminal shows a clear gap. Pin it with widget, terminal and desktop tests, and write the rule into the design docs.
created_at: 2026-12-05T02:08:20Z
author: fead388eb4844f05326b9239a5ea2c2f00fb4647f65193ff9922fba6f59e6f3d
model: claude/claude-opus-5-5
machine: aura-rus434-fead
todos:
- id: button-gap
  content: Write IconLabel as IconView Small + ICON_GAP + label in Button::content_text; update docs comments
  status: pending
- id: widget-tests
  content: Update and add button/copy_button tests pinning gap and mark width
  status: pending
- id: terminal-test
  content: 'Add terminal test: OUTPUT copy button gap, hover over gap, click on gap copies'
  status: pending
- id: desktop-test
  content: 'Add desktop brush test: no ink in gap cell, hover fill spans icon to label'
  status: pending
- id: fix-fallout
  content: Run widget/terminal/desktop tests and fix expectations broken by the extra column
  status: pending
- id: docs
  content: Add the icon+label gap rule to design-system.md and STYLEGUIDE.md
  status: pending
- id: changelog
  content: Write changelog.d/copy-button-gap-between-icon-and-text-rus434.md
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, file size check, then git_ship
  status: pending
---

# Copy button icon-label gap

Give every icon+label Button (the labelled Copy button first) the same spacing a list row uses, the icon's two-column ICON_COLUMNS followed by ICON_GAP, so the desktop's two-cell icon no longer touches its label and the terminal shows a clear gap. Pin it with widget, terminal and desktop tests, and write the rule into the design docs.

## Todos

- [ ] Write IconLabel as IconView Small + ICON_GAP + label in Button::content_text; update docs comments
- [ ] Update and add button/copy_button tests pinning gap and mark width
- [ ] Add terminal test: OUTPUT copy button gap, hover over gap, click on gap copies
- [ ] Add desktop brush test: no ink in gap cell, hover fill spans icon to label
- [ ] Run widget/terminal/desktop tests and fix expectations broken by the extra column
- [ ] Add the icon+label gap rule to design-system.md and STYLEGUIDE.md
- [ ] Write changelog.d/copy-button-gap-between-icon-and-text-rus434.md
- [ ] fmt, clippy -D warnings, file size check, then git_ship

<!-- end of generated header: edit below -->

## Why the icon touches "Copy"

Every labelled copy button is a `CopyButton` (`crates/ui/aura-ui-widgets/src/components/copy_button.rs`) built on `Button` with `ButtonContent::IconLabel`. `Button::content_text` in `crates/ui/aura-ui-widgets/src/components/button.rs` writes that as `format!("{} {label}", icon.glyph(hosted))`: the glyph, one space, then the label.

The desktop paints a hosted icon character across its own cell and the next one. `draw_char` in `crates/surface/aura-desktop/src/shapes/icon.rs` says the next cell "must be blank (one cell is too narrow for an icon)". The single space is therefore taken up by the icon, and "Copy" starts in the very next cell, which matches the screenshot. In a terminal, `⧉` gets one column and one space. Fonts that draw `⧉` wider than its cell leave no visible gap there either.

The design system already has a rule for an icon beside words, in list rows: an `ICON_COLUMNS` (2) icon column, then `ICON_GAP` (1), then the name. That gives `NAME_COLUMN`. Buttons never followed it. The fix is to apply that rule to buttons.

The copy buttons this covers are the merge run's `OUTPUT` heading (`renderer/detail/output_copy.rs`, the "record syncs" output is under it), code blocks (`code_block::CODE_COPY`), headings via `ListHeading::with_button`, the run log header (Large), and native-chat row copies on the desktop, which paint the grid's cells. The other two `IconLabel` buttons, Launch in `channel_queue/modal.rs` and "Send Now" in `queue_panel/actions.rs`, pick up the same spacing. The desktop's own code-block copy (`aura-desktop/src/chat/code.rs`) and the INFO copies are icon-only, so they are left as they are.

## The change

In `Button::content_text`, for `ButtonContent::IconLabel`, write the icon as an `IconView` at `IconSize::Small` (the glyph padded to `ICON_COLUMNS`), then `ICON_GAP` blanks, then the label. Use `crate::design::ICON_GAP`, not a literal. A small labelled copy button then reads ` ⧉  Copy ` in a terminal. Hosted, it is the private-use glyph, the blank the desktop draws it across, one gap cell, and then `Copy`. `ButtonContent::Mark` with words keeps a single space, because a mark such as `←` is a one-cell text glyph that the desktop draws as text. Update the module doc diagram in `button.rs` and `copy_button.rs` to match.

`width()`, `text()`, `glyph_offset()` and the text-button mark all come from `content_text`, so:

- The button's cells, its hover style and its `text_button_mark` width cover the icon, the gap and the label. The desktop's hover fill (`text_button_box` in `paint/brush/buttons.rs`) spans that width, so it covers all three.
- `CopyButton::button` still sizes both states to the wider of `Copy` and `Copied`, so nothing moves when it flips.
- Every caller places the button with `button.width()`: `output_copy::add_button`, `ListHeading`'s `action_columns` and `button_columns`, code block `render_copyable`, run log header, and `App::add_copy_button` areas. They all make room for the one extra column, cut or drop the heading text the way they already do, and record the wider hit area. No caller hard-codes the old width. That still needs checking while building, by running the tests and grepping for fixed 9 or 11 column counts near copy buttons.

## Tests

- **Widget, `button/tests.rs`**: update the expected strings to ` ⧉  Copy ` and `  ⧉  Copy  `. Add a table-driven test over `IconLabel` buttons, both sizes and hosted or not. It asserts that the label starts `ICON_COLUMNS + ICON_GAP` columns after the glyph, that the columns between are blank, and that `text_button_mark` on a styled cell reports the button's full `width()`. That last check means the hover and hit area cover icon, gap and label.
- **Widget, `copy_button.rs` tests**: update to `⧉  Copy` and `✓  Copied`, and assert the same gap in both states.
- **Terminal, `renderer/tests/merge_entry_panel.rs`**: add a test on the `OUTPUT` heading's copy button, plain and with `set_host_panels`. Find the copy glyph and the `Copy` cells and assert the label is `ICON_COLUMNS + ICON_GAP` columns after the glyph. Then move the pointer onto the gap cell and assert the glyph, gap and label cells all take the button hover fill. Finally click the gap cell and assert the output is copied. If this file would pass 500 lines, put the test in a new `renderer/tests/copy_button_gap.rs` module instead.
- **Desktop, `paint/brush/buttons/tests.rs`**: paint a hosted labelled copy `Button` on a row wide enough for it. Assert that no mask (ink) quad falls inside the gap cell, so the icon's two cells end before the gap and the label starts after it. Then paint it lit and assert the rounded hover fill reaches from left of the glyph's cell to right of the label's last cell. If the file would pass 500 lines, split the new test into a sibling module.
- Fix any other test that breaks from the extra column, such as code block narrow-width thresholds or heading truncation expectations, by updating the expected values. Do not change the behavior to keep them passing.

## Docs and changelog

- `docs/design-system.md`: in the token table, extend `ICON_GAP` to read "Between the icon column and the name, and between a button's icon and its label". Under `Button`, add a sentence saying an icon with words is the icon's `IconSize::Small` columns, then `ICON_GAP`, then the label, so the desktop's two-cell icon never touches it. Update `CopyButton`'s `⧉ Copy` / `✓ Copied` text to show the gap.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: next to the existing pointer to the design system, near line 9, add the button rule in a line and update the `⧉ Copy` mention near line 932.
- `repos/aura-harness/changelog.d/copy-button-gap-between-icon-and-text-rus434.md`: add a `### Copy button has a gap between its icon and label` entry under `##### Fixed`.

## Checks

From `repos/aura-harness`, run `cargo fmt --all` and then `cargo clippy --workspace --all-targets -- -D warnings`. Run `cargo test -p aura-ui-widgets`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, then `bash scripts/check_file_size.sh`. Ship with `git_ship`. The current branch is already this task's.
