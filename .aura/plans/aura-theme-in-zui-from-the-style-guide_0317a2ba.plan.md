---
name: Aura theme in zui from the style guide
overview: Add `zui::kit::aura`, the Aura theme built from `repos/zui/docs/styleguide.md`, make it the one source of Aura's colours and the base theme of both the terminal and the desktop, and rename the desktop chrome's `panel-title` class.
created_at: 2026-12-09T07:29:28Z
author: 799f48ac9ad0a030e940f242cbb4f2e6fd39efd3beaea8840f61e185b79a5db5
model: claude/claude-opus-5-5
machine: aura-rus772-799f
todos:
- id: zui-aura
  content: Add zui::kit::aura (palette.rs, sizes.rs, mod.rs, tests.rs) with the guide's colours, roles, cell and pixel tokens and fonts
  status: pending
  phase: 'Phase 1: zui'
- id: zui-docs
  content: Record the Aura theme and each disagreement's choice in design.md; update styleguide §11 and README
  status: pending
  phase: 'Phase 1: zui'
- id: terminal
  content: 'Terminal: cyber.rs constants from zui, zui_look palette mapping and theme on aura::theme(), TermColors/chrome/button look on the shared roles, aura_ui::zui_look::tokens replaced with a tie-in test'
  status: pending
  phase: 'Phase 2: app'
- id: desktop
  content: 'Desktop: Palette gains surface/secondary/warning/error, zui_paint builds on aura::theme() and window_lengths, title bar front tab on selection, font names from zui, chrome title class renamed'
  status: pending
  phase: 'Phase 2: app'
- id: goldens
  content: Regenerate terminal and desktop goldens, take after snapshots, publish a before/after page
  status: pending
  phase: 'Phase 3: verify'
- id: checks
  content: fmt, clippy, tests for zui and the harness UI crates; changelog fragments; ship
  status: pending
  phase: 'Phase 3: verify'
---

# Aura theme in zui from the style guide

Add `zui::kit::aura`, the Aura theme built from `repos/zui/docs/styleguide.md`, make it the one source of Aura's colours and the base theme of both the terminal and the desktop, and rename the desktop chrome's `panel-title` class.

## Todos

- [ ] Add zui::kit::aura (palette.rs, sizes.rs, mod.rs, tests.rs) with the guide's colours, roles, cell and pixel tokens and fonts
- [ ] Record the Aura theme and each disagreement's choice in design.md; update styleguide §11 and README
- [ ] Terminal: cyber.rs constants from zui, zui_look palette mapping and theme on aura::theme(), TermColors/chrome/button look on the shared roles, aura_ui::zui_look::tokens replaced with a tie-in test
- [ ] Desktop: Palette gains surface/secondary/warning/error, zui_paint builds on aura::theme() and window_lengths, title bar front tab on selection, font names from zui, chrome title class renamed
- [ ] Regenerate terminal and desktop goldens, take after snapshots, publish a before/after page
- [ ] fmt, clippy, tests for zui and the harness UI crates; changelog fragments; ship

<!-- end of generated header: edit below -->

## The Aura theme in zui

A new folder `repos/zui/src/kit/aura/` (exposed as `zui::kit::aura`) carries the style guide:

- `palette.rs`: the cyber palette's colours as constants with the guide's names (`BACKGROUND` #191919, `SURFACE` #242424, `HOVER` #2e2e2e, `SELECTED` #383838, `LINE` #5a5a5a, `TEXT_STRONG` #ffffff, `TEXT` #f2f2f2, `TEXT_SECONDARY` #b3b3b3, `TEXT_MUTED` #808080, `TEXT_FAINT` #5a5a5a, `ACCENT` #01f4cb, `ERROR` #e06c75, `KEYWORD` #cb01f4, `ON_TEXT_SELECTION` #000000), and `Palette<C>`, a struct of the guide's colour roles, generic over the colour type so the terminal can carry its own colours through it. `Palette::CYBER` is the default; `Palette::roles()` is the one table from a role to a zui token, and `Palette::tokens()` builds the colour tokens from it. The guide's secondary text tier gets its own token, `aura.color.text-secondary`.
- `sizes.rs`: the guide's spacing, radii, sizes, type and motion in cells (space 0/1/2/4 columns, square cells, menu at least 26 columns, Geist Mono (`Family::Mono`) for labels, headings and code, Inter (`Family::Sans`) for body and prose, 150 ms cubic ease-out, tooltip after 600 ms, copied for 2 s), and `window_lengths(column)` with the pixel spacing and the 3 px corners for a GPU window. `FONT_MONO` and `FONT_SANS` name the two families.
- `mod.rs`: `aura::tokens()` and `aura::theme()`, the kit's sheet over Aura's tokens, named `aura`. `kit::theme()` stays the neutral fallback.

## One source for the app's colours

- `themes/cyber.rs` takes its constants from `zui::kit::aura`, so the hex values exist once.
- The terminal (`aura_ui_widgets::zui_look`) maps `ThemeColors` to a `Palette<TermColor>` in one function and builds its theme as `aura::theme()` with those colours; `TermColors`, the terminal chrome's colours and the button look use the same roles instead of tables of their own.
- The desktop (`aura_desktop::zui_paint`) maps its `Palette` to a `zui::kit::aura::Palette` (adding the surface, secondary, warning and error colours it lacks) and builds its theme on `aura::theme()` plus the pixel lengths. `aura_ui::zui_look::tokens()` is replaced by the zui theme's cell tokens, with a test that ties them to `aura_ui::design`'s constants. The desktop's default font names come from `FONT_MONO` and `FONT_SANS`.

## Where the two front ends disagreed

Each choice follows the style guide (§11) and is recorded in `design.md`:

- `color.surface`: #242424 (the desktop had #383838). The title bar's front tab and the open overview box move to `color.selection`, so they keep the guide's `selected` fill.
- `color.selection`: #383838, the selected row (the desktop had the accent); its ink is `text-strong` #ffffff (the desktop had black).
- `color.text`: #f2f2f2 (the terminal had #b3b3b3, which becomes `aura.color.text-secondary`). The terminal's button hover words follow the guide's hover rule and brighten to `text`.
- `color.warning`: the accent (the desktop left the kit's amber).

## The chrome's title class

`panel-title` and `panel-title-text` in `aura-desktop/src/chrome` become `panel-bar-title` and `panel-bar-title-text`, as constants in `chrome/style.rs`, so they no longer share a name with `zui::kit::panel::TITLE`.

## Goldens, screenshots and checks

Whole-window snapshots (`AURA_DESKTOP_SNAPSHOTS`) are taken before and after; the terminal (`AURA_UPDATE_GOLDENS=1`, then the trim) and desktop (`AURA_DESKTOP_BLESS=1`) goldens are regenerated and the changed ones listed. A before/after page is published. fmt, clippy and tests run for zui, aura-ui, aura-ui-widgets, aura-ui-terminal and aura-desktop; changelog fragments go in `repos/zui/changelog.d/` and `repos/aura-harness/changelog.d/`; then the branch ships through the merge queue.
