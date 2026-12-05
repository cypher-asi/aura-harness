---
name: 'Numbered tabs: selected-only accent border'
overview: Give the numbered tab in front the accent bottom border, as thick as the channel tabs' border and drawn by the same stroke-width function. Move the "agent working" mark from an underline to a small accent dot, so no unselected tab is ever underlined.
created_at: 2026-12-04T19:22:56Z
author: a61afd66fc4813670ba5ebcae099938e27ce2fc079a4cf1abdb01ac16bfdc390
model: claude/claude-opus-5-5
machine: aura-rus393-a61a
todos:
- id: branch
  content: git_start_task off latest main
  status: pending
- id: width
  content: Use shapes::icon::line_width in chrome and tab_bar pens; document it as the tab border thickness
  status: pending
- id: border
  content: Draw the front tab's bottom accent stroke; replace busy underline with a corner dot; update docs
  status: pending
- id: tests
  content: Add selected-only border, busy-dot and channel-thickness-equality tests
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size script, cargo test -p aura-desktop --lib
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Numbered tabs: selected-only accent border

Give the numbered tab in front the accent bottom border, as thick as the channel tabs' border and drawn by the same stroke-width function. Move the "agent working" mark from an underline to a small accent dot, so no unselected tab is ever underlined.

## Todos

- [ ] git_start_task off latest main
- [ ] Use shapes::icon::line_width in chrome and tab_bar pens; document it as the tab border thickness
- [ ] Draw the front tab's bottom accent stroke; replace busy underline with a corner dot; update docs
- [ ] Add selected-only border, busy-dot and channel-thickness-equality tests
- [ ] fmt, clippy -D warnings, file-size script, cargo test -p aura-desktop --lib
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Why tab 2 is underlined today

The numbered tab row is drawn by `Bar::tabs_quads` in `crates/surface/aura-desktop/src/tab_bar/quads.rs`. The tab in front gets only a `palette.selection` fill. It gets no border. The thick accent underline is the **busy mark**: `if item.busy { thick = 2.0 * pen.line; ... palette.accent }`. `Item::busy` is set from `Tab::busy()` (`tab.rs`), which is true while any agent of that tab runs. In the screenshot, tabs 1 and 2 both had a working agent. So the underline was not hover and not stale state. It was an intended activity mark that looks like a selected border, at twice the channel tabs' thickness.

The channel tabs (`chrome/tabs/draw.rs`, `TabStrip::tab_box`) draw their accent border `pen.line` thick. Chrome's `Pen::line` is `(font_size / 14.0).round().max(1.0)` (`chrome/quads.rs:84`), and the tab bar computes the same value inline (`tab_bar/quads.rs:57`). `shapes::icon::line_width(metrics)` already holds that formula.

The terminal UI has no numbered tab row. Its header (`aura-ui-terminal/src/renderer/app_header.rs`) shows only "AURA CLI", the status and the hamburger. Nothing to change there.

## The change

- **One thickness source.** In `chrome/quads.rs` and `tab_bar/quads.rs`, replace the two inline formulas with `crate::shapes::icon::line_width(&model.metrics)`. Update the doc on `line_width` and on chrome's `Pen::line` to say this value is also the tabs' accent border thickness, under the channel tabs and the numbered tabs alike. The chrome change is one line, so it stays clear of RUS376's side panel tab work.
- **Selected-only border.** In `tabs_quads`, the front tab keeps its selection fill and also gets a full-width accent stroke along its bottom edge, `pen.line` thick, at `rect.y + rect.height - pen.line`. This places it the same way as `bottom_stroke` in the channel tabs. Unselected tabs get no stroke, hovered or busy. A hovered tab keeps only its hover fill.
- **Busy as a dot.** An agent at work is now shown by a small round accent dot in the tab's top-right corner, on the front tab or any other. Its side is about a sixth of the box height (at least two strokes), it is inset from the corner by one stroke, and it is drawn with `fill_round` at half its side as the radius. The information stays, it no longer looks like selection, and the label stays readable.
- Update the doc comments in `tab_bar.rs` (module doc), on `tabs_quads` and on `Item::busy` to describe the new look.

## Tests

Add these tests to `tab_bar/tests.rs`, which has about 280 lines and stays under 500:

- `only_the_tab_in_front_has_the_accent_border`: 3 tabs, with tabs 0 and 1 busy as in the screenshot, and the pointer over tab 2. For each `front` in 0..3, render `Bar::quads` and collect the solid square accent quads that span a tab's full width at its bottom edge. Assert there is exactly one, under the front tab, and that its height equals `line_width(&metrics)`.
- `a_working_tab_shows_a_dot_not_an_underline`: a busy unselected tab draws a rounded accent quad inside its box's top-right quarter, and no full-width accent stroke.
- `the_numbered_tabs_border_is_as_thick_as_the_channel_tabs`: for font sizes 14, 21 and 28, build a `crate::chrome::Chrome` with one chat bar in `TabStyle::Bottom`, with the accent resting on the shown tab (same `PaneChrome` setup as `chrome/tabs/tests.rs`). Render it with `Chrome::quads` and read the accent stroke's height. Render a `Bar` at the same metrics and assert the front tab's border height is equal. If the chrome setup makes the file too long, put it in a sibling module `tab_bar/border_tests.rs`.

## Decisions

- The busy mark becomes a corner dot, not an underline. A dot can't be mistaken for the selected border and still shows activity on every tab, the front one included.
- The front tab's border is drawn whatever the theme's `TabStyle` is, because the user asked for it outright. Channel tabs in the `Borderless` style still draw none.
- The shared value is the existing `shapes::icon::line_width`, so no new constant is added. The cross-test locks the two rows together.

## Finishing

- Pull main first (`git_start_task` makes the branch off the latest main).
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh` and `cargo test -p aura-desktop --lib` from `repos/aura-harness`.
- Add `repos/aura-harness/changelog.d/numbered-tabs-selected-only-border-same-rus393.md`, then call `git_ship`.
