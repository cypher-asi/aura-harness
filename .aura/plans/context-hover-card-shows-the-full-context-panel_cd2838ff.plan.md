---
name: Context hover card shows the full CONTEXT panel
overview: Make the card the pointer on the context ring opens draw the exact lines the CONTEXT panel draws, from one shared function, in the terminal and the desktop app alike, scrolling when it is taller than the room above the ring and staying open while the pointer is on it.
created_at: 2026-12-05T20:26:47Z
author: e3b93c237d1a2325445ed5e489e00a8586e34c8087f5c605e247358b7f5fc95a
model: claude/claude-opus-5-5
machine: aura-rus483-e3b9
todos:
- id: shared-lines
  content: Split the CONTEXT panel body into shared lines/meta/body_width in modals/context.rs
  status: pending
- id: card-state
  content: Add ContextCard state, on_context_card, context_card_mouse and hover_target mapping in the app
  status: pending
- id: card-render
  content: Rewrite context_popup.rs on the shared lines with scrolling, scrollbar and placement; wire popups.rs
  status: pending
- id: slim-indicator
  content: Drop ContextShare and summary fields from ContextIndicator and context_indicator.rs
  status: pending
- id: desktop
  content: Remove the desktop's own card painting and skip chat glide over the context card
  status: pending
- id: tests
  content: Add same-content, stay-open/scroll/click tests and update existing context tests
  status: pending
- id: docs
  content: Update STYLEGUIDE, desktop-native-chat doc, module docs and add changelog entry
  status: pending
- id: gates-ship
  content: Run fmt, clippy, tests and check_file_size.sh, then git_ship
  status: pending
---

# Context hover card shows the full CONTEXT panel

Make the card the pointer on the context ring opens draw the exact lines the CONTEXT panel draws, from one shared function, in the terminal and the desktop app alike, scrolling when it is taller than the room above the ring and staying open while the pointer is on it.

## Todos

- [ ] Split the CONTEXT panel body into shared lines/meta/body_width in modals/context.rs
- [ ] Add ContextCard state, on_context_card, context_card_mouse and hover_target mapping in the app
- [ ] Rewrite context_popup.rs on the shared lines with scrolling, scrollbar and placement; wire popups.rs
- [ ] Drop ContextShare and summary fields from ContextIndicator and context_indicator.rs
- [ ] Remove the desktop's own card painting and skip chat glide over the context card
- [ ] Add same-content, stay-open/scroll/click tests and update existing context tests
- [ ] Update STYLEGUIDE, desktop-native-chat doc, module docs and add changelog entry
- [ ] Run fmt, clippy, tests and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

There are three separate renderings of the context today, and they have drifted apart.

- The CONTEXT panel (`crates/ui/aura-ui-terminal/src/renderer/modals/context.rs`) is a `Modal` built from an `Info` body. It has a meta line (`◔ 25% of 200k`), a USED section with the source note and the stacked bar, a PARTS section where each part has its tokens and share (free space included), and a PROJECT INSTRUCTIONS section listing files and their tokens. With no count yet it shows "Nothing yet".
- The terminal hover card (`renderer/context_popup.rs`) has its own summary line, the bar and part rows with tokens only. It has no shares, no free-space row, no notes and no instructions, and it drops rows when the space is short.
- The desktop app (`crates/surface/aura-desktop/src/context.rs`, via `App::set_host_rings`) skips the terminal card and paints its own panel. It builds that panel from `ContextIndicator.summary_left`, `summary_right` and `parts: Vec<ContextShare>`, which hold even less than the terminal card.

The card closes as soon as the pointer leaves the ring button, because only `context_ring_button()` maps to `HoverTarget::ContextRing`. A wheel turned over the card scrolls whatever is under it.

## One rendering path

Split the panel's body out of `modals/context.rs` into shared functions and re-export them from `modals/mod.rs`:

- `lines(app, usage: Option<&ContextUsage>, width, theme) -> Vec<Line<'static>>` builds everything the panel's body shows today: USED, the bar, PARTS and PROJECT INSTRUCTIONS, or "Nothing yet".
- `meta(app, usage) -> Option<String>` returns `◔ 25% of 200k`.
- `body_width(screen, theme)` returns the panel's body width (`Modal::new("CONTEXT", theme).body_width(screen)`).

`render` for the panel becomes a thin wrapper that calls these. `bar` and `cell` become private to the module, because nothing outside needs them any more.

The card in `context_popup.rs` calls the same `lines` and `meta`. Its width is the panel's body width plus the frame's 4 columns, capped to the Chat column. On a wide screen the lines are therefore laid out at exactly the panel's width and come out identical. The frame stays `popup_block` with the `CONTEXT` title and the meta right-aligned on the top border, as the panel has it. The bottom hint becomes `click to open`, since the card now shows all the details already.

## The desktop draws the same card

Drop the desktop's own card. `context_popup::render` no longer returns early under `host_rings`, so the card is drawn into the grid as a popup. The desktop already paints popups as its overlay layer (`paint/overlay.rs`), as it does the slash menu and the hover cards, and already routes the pointer over them to the grid cell (`shell/pointer/overlay.rs`). The desktop keeps drawing only the ring, the share and the lit fill.

That makes `ContextIndicator.summary_left`, `summary_right`, `parts` and the `ContextShare` type dead. Remove them from `app/context_panel.rs`, `app/mod.rs` and `lib.rs`, and remove `share_of`, `shaded` and `summaries` from `renderer/context_indicator.rs`; the share string beside the ring is computed as before. In `aura-desktop/src/context.rs`, remove `card`, `contents`, `bar`, `part_row` and `Column`, and update its test so the ring is lit while hovered and no card panel is painted. The bar half of the test that no two parts look alike moves to `modals/context.rs`.

## Fitting, scrolling and staying open

The card keeps its anchor: its right edge sits on the ring's, its bottom border on the row above the ring, and it stays within the Chat column's columns and below its top. Its height is the number of lines plus the borders, capped by the room above the ring. When the lines are more than fit, the card scrolls: `Paragraph::scroll` sets the offset, and a scrollbar is drawn on the right border, styled like the `Modal` one. With no room for a single line, or fewer than 24 columns, there is no card.

New state in `app/context_panel.rs` is a `ContextCard { area, scroll, max_scroll }` field on `App` (one line in `app/mod.rs`). It comes with these methods:

- `set_context_card(Option<(Rect, usize)>)` is called from `renderer/popups.rs` every frame, with `None` under a modal, off Home, or when no card is drawn. It clamps the scroll, and resets the scroll when the card closes.
- `context_card_scroll()` returns the current scroll for the renderer.
- `pub fn on_context_card(column, row) -> bool` reports whether a cell is on the card. It is public so the desktop can use it.
- `context_card_mouse(mouse) -> bool` is called in `mouse_taken_first` after the modal and shell checks and before the stop button, and only when no context menu is open. On the card, a move keeps `HoverTarget::ContextRing`, the wheel scrolls the card by `WHEEL_ROWS` (made `pub(super)` in `mouse.rs`), and a left press opens the panel. A press or a move on the card therefore never reaches the input box, the plan bar or the stop button under it. Drags and releases pass through.

`hover_target` in `app/mouse.rs` also maps a cell on the card to `HoverTarget::ContextRing`, so paths that recompute the hover, such as a button release, keep the card open. On the desktop, `shell/glide.rs` `glide_wheel` skips its pixel glide of the chat when `tui.on_context_card(at)`. The wheel then goes to the terminal UI and scrolls the card.

The card is rebuilt every frame from `app.context_usage()` and the HUD, exactly as the panel is, so it updates live.

## Tests

The tests go in `renderer/tests/context_panel.rs`, plus small unit tests in the touched modules:

- A new test checks that the card shows what the panel shows. It hovers the ring and collects the text inside the card's borders. It then opens `/context`, collects the text inside the panel's borders, and asserts that the two non-blank line lists are equal and that both carry the meta.
- The current card test is updated to the full content: the USED note, a share per part, the Free space row and the new hint.
- A new test checks that the card stays open with the pointer on it, scrolls and opens the panel. It uses a short screen (`render_rows_sized`): moving into the card keeps it, the wheel over it changes its first line, and a press on it opens the CONTEXT dialog.
- The host-rings test is updated: the cells under the ring are still blank, the card is now drawn in the grid for the desktop to paint, and the snapshot keeps `percent`, `share` and `hovered`.
- `context_popup.rs` gets unit tests of the card's columns and rows, including a scrolled short column.

## Docs and gates

The docs are updated to match the new behaviour:

- the Context card entry in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, with its diagram and the desktop paragraph near line 2055;
- the `set_host_rings` row in `docs/desktop-native-chat.md`;
- the module docs of the touched files;
- the doc of `HoverTarget::ContextRing`.

The changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`.

All gates run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then ship with `git_ship`. The work uses the current fresh task branch `aura/context-hover-popup-full-panel-content-rus483`.

## What could go wrong

- The desktop card loses its pixel-drawn bar and gets the panel's glyph bar instead. That is intended, because the popup should look like the panel.
- The card can cover the stop button. Taking the press on the card first stops that press from cancelling a turn by accident.
- RUS481 and RUS474 touch nearby right-panel and member-card files, but not these ones. If the queue reports a conflict, merge main and ship again.
