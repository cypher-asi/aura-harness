---
name: Aura style guide in zui
overview: 'Write repos/zui/docs/styleguide.md: the one reference for Aura''s look, taken from the values the app draws today, with CSS custom properties the aura.ai website can copy.'
created_at: 2026-12-09T06:05:12Z
author: a8775ee861517252325e7a7f299b632569e88ea1a4e0c49c103a8d8f90b6208d
model: claude/claude-opus-5-5
machine: aura-ude2-a877
todos:
- id: write
  content: Write repos/zui/docs/styleguide.md from the app's real tokens
  status: pending
- id: link
  content: Link it from repos/zui/README.md and add a zui changelog.d entry
  status: pending
- id: ship
  content: Ship through the merge queue
  status: pending
---

# Aura style guide in zui

Write repos/zui/docs/styleguide.md: the one reference for Aura's look, taken from the values the app draws today, with CSS custom properties the aura.ai website can copy.

## Todos

- [ ] Write repos/zui/docs/styleguide.md from the app's real tokens
- [ ] Link it from repos/zui/README.md and add a zui changelog.d entry
- [ ] Ship through the merge queue

<!-- end of generated header: edit below -->

## Sources

The values come from the code the app runs, not a new palette:

- Colours: the night `cyber` theme, `aura_ui_widgets::themes::cyber` (`ThemeColors`), and the desktop's `grid::Palette` and `zui_paint::colors`.
- Sizes and motion: `aura_ui::design`, `aura_ui::zui_look`, `aura_ui::popup`, and the desktop's `theme.rs`, `grid.rs`, `shapes`, `tab_bar.rs`.
- Layout: `aura_ui_terminal::renderer::columns` and the `STYLEGUIDE.md` sections on borders, panel headers and the desktop window.

## Document

One new file, `repos/zui/docs/styleguide.md`, plus a one-line link in the zui README. It has these sections:

- Palette, as named tokens with hex values, the code location of each, and where the app uses it.
- Text tiers, accent and states, borders, spacing, radii, type and motion, all in px at the default 14px font.
- Panel layout, with a diagram.
- Inconsistencies, with the value picked for each.
- A CSS `:root` block.

There is no code change, so RUS764's refactor isn't touched.

## Decisions

- The accent is the cyber green `#01f4cb`. Success and warning are that same accent, as in the app; error is `#e06c75`.
- Where the terminal and desktop zui themes disagree (`color.surface`, `color.selection`, `color.text`), the theme field the app paints with most wins, and the doc says so.
- The kit's default night palette in `zui-kit/src/theme.rs` is not Aura's look. The doc says so, so the refactor doesn't take it for Aura's look.
