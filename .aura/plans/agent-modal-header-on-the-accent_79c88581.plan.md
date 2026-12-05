---
name: Agent modal header on the accent
overview: Fill the whole title bar over a channel member's chat (the agent modal) in the desktop app with the theme's accent, and draw everything on it (name, code and role, tabs, PLAN, expand and close buttons, their hover states) in a dark ink taken from the theme tokens.
created_at: 2026-12-04T15:25:28Z
author: 332ce836ef1700686c1e1edd3d766049d6d32b00e7fbc74e273ab7f4d15f9bf5
model: claude/claude-opus-5-5
machine: aura-rus352-332c
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: palette
  content: Add Palette::on_accent from theme tokens in grid.rs and light_stroke in shapes/mod.rs
  status: pending
- id: layout
  content: Add BarLayout::header and set it in chrome/layout.rs
  status: pending
- id: quads
  content: Fill header bars with the accent and draw them with an on-accent pen in chrome/quads.rs; drop header_ink
  status: pending
- id: docs
  content: Update chrome/mod.rs and TitleStyle docs; add changelog.d fragment
  status: pending
- id: tests
  content: Add fill, ink, hover and contrast tests in chrome/tests/chat_header.rs
  status: pending
- id: verify
  content: Run fmt, clippy, aura-desktop tests and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report the queue entry id
  status: pending
---

# Agent modal header on the accent

Fill the whole title bar over a channel member's chat (the agent modal) in the desktop app with the theme's accent, and draw everything on it (name, code and role, tabs, PLAN, expand and close buttons, their hover states) in a dark ink taken from the theme tokens.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add Palette::on_accent from theme tokens in grid.rs and light_stroke in shapes/mod.rs
- [ ] Add BarLayout::header and set it in chrome/layout.rs
- [ ] Fill header bars with the accent and draw them with an on-accent pen in chrome/quads.rs; drop header_ink
- [ ] Update chrome/mod.rs and TitleStyle docs; add changelog.d fragment
- [ ] Add fill, ink, hover and contrast tests in chrome/tests/chat_header.rs
- [ ] Run fmt, clippy, aura-desktop tests and check_file_size.sh
- [ ] git_ship and report the queue entry id

<!-- end of generated header: edit below -->

## What the user sees today

Clicking a member in a channel's MEMBERS panel puts that member's own chat in the chat panel, with a closable bar on top: CHAT and TERMINAL tabs, the member's name in the middle, its code and role at the right, then the PLAN, expand and close boxes. In the desktop app that bar is drawn by `crates/surface/aura-desktop/src/chrome` (the terminal UI only leaves the two empty framed rows, `HOSTED_HEIGHT`). The bar's pane carries `TitleStyle::AgentHeader`, and today only the small box around the name is filled with `palette.accent`, its text in a hard-coded `header_ink()` (`0x1a1a1a`) in `chrome/quads.rs`. Everything else on the bar keeps the normal look: faint tab outlines, muted labels, the info in muted gray and hover fills in `palette.hover`, which is a dark gray that would hide dark ink.

## The look

The whole bar of an agent header becomes one accent block: from the outer edge of the panel's top border stroke, over the left and right border strokes, down to the top of the body's top rule, which stays whole underneath as the divider. Square corners, so it reads as a solid cap on the panel. On it:

- The name, the code and role info, and the shown tab's label are in the ink.
- Other tab labels and resting icons are the ink mixed 75% into the accent, still dark but a step back, so the shown tab stays distinguishable even with the borderless tab style.
- The shown tab's outline, and the accent swipe between tabs, are drawn in the ink; resting outlines are the ink mixed 40% into the accent.
- A box under the pointer (close, expand, PLAN, tabs) is filled with the accent mixed 25% toward the theme background: darker on night themes, lighter on the day theme, so dark ink keeps a contrast above 4.5:1 on every built-in theme. The chrome has no separate pressed look, so hover is the only state to keep legible.

Other bars, including the detail bar shown when a file opens over a member's chat (`TitleStyle::Boxed`), are unchanged.

## Theme tokens instead of hard-coded colors

`Palette` in `crates/surface/aura-desktop/src/grid.rs` gets an `on_accent: Color` field, set in `Palette::from_theme` from existing tokens: the theme's `background` on night themes and its `foreground` on the day theme (`theme.fills_background()`), with the existing light/dark fallbacks when a token is `Reset`. `header_ink()` is deleted.

A helper in `chrome/quads.rs`, `accent_palette(&Palette) -> Palette`, makes the palette for drawing on an accent fill: `text`, `fg` and `accent` become `on_accent`, `muted` and `faint` the mixes above (`Color::mix` in `geom.rs`), `hover` the background mix. Because the tabs (`chrome/tabs/draw.rs`), `icon_box`, `tab_box` and the title all draw from `pen.palette`, swapping the pen's palette recolors the whole bar without touching their code.

## Code changes

- `chrome/mod.rs`: `BarLayout` gets `header: bool`; the module doc's paragraph on the member's name is rewritten to describe the filled bar.
- `chrome/layout.rs`: `bar_layout` sets `header` from `pane.title_style == TitleStyle::AgentHeader`, so the bar is filled even when the name has no room and is left out.
- `shapes/mod.rs`: `light` is split so a `pub(crate) fn light_stroke(cell_width: f32) -> f32` gives the grid's border stroke width.
- `chrome/quads.rs`: `Pen` gets `border` (that stroke width, from `model.metrics.cell.width`) and a `Pen::on_accent()` returning a copy with `accent_palette`. `Chrome::quads` checks `bar.header`: if set it first calls a new `header_fill(pen, bar, out)` that fills the stroke-aligned rectangle described above with the accent into `out.under`, then draws the rest of that bar with the on-accent pen. `info_quads` takes its color as a parameter, the pen's `on_accent` on a header bar and `info.color` elsewhere. `title_box_quads` for `AgentHeader` no longer fills a box and returns `palette.on_accent`.
- `crates/ui/aura-ui-terminal/src/app/panes.rs`: the `TitleStyle::AgentHeader` doc says the whole bar is on the accent.
- `repos/aura-harness/changelog.d/agent-modal-header-accent-background-rus352.md`: a `Changed` entry.

The terminal-only (non-hosted) member bar is out of scope; the task is the desktop app.

## Tests

In `crates/surface/aura-desktop/src/chrome/tests/chat_header.rs`, using the existing `member_bar` fixture and a `draw` helper like the one in `icon_buttons.rs`:

- The member bar's first solid quad is the accent and covers the bar's rect, reaching past its top, left and right edges by the border stroke; the plain chat bar of `four_panes()` has no accent fill.
- Every glyph quad in `out.over` inside the bar, and every icon mask in `out.under`, is drawn in `on_accent` or the muted mix, never the base palette's `text`, `muted` or `accent`.
- With the pointer on the close box, its fill is the on-accent hover, not `palette.hover` and not the accent, and the cross is in the ink.
- Table-driven over `cyber`, `day`, `matrix`, `synthwave` and `minimal`: `on_accent` has at least 4.5:1 contrast on the on-accent hover fill and at least 4:1 on the accent itself (the day theme's teal is about 4.1:1).
- The existing `a_members_header_is_the_accent_with_dark_text_and_no_edge` test becomes a test that the header title draws no quads and returns `on_accent`, and that `Boxed` is unchanged.

## How it is checked

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-desktop` (plus `-p aura-ui-terminal` for the doc touch) and `bash scripts/check_file_size.sh`. Then `git_ship`, and report the queue entry id when it lands.

## Decisions

- **Ink token:** `background` on night themes, `foreground` on day. Both are existing theme tokens and always dark.
- **Hover:** the accent mixed 25% toward the theme background, rather than an inverted dark box. The button keeps its dark ink and stays readable on every built-in theme.
- **Extent:** the fill covers the top and side border strokes of the header rows but leaves the body's top rule visible as the divider. Corners are square.
