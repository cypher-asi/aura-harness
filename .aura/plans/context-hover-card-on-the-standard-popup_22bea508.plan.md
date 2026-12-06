---
name: Context hover card on the standard popup
overview: Draw the context-ring hover card in the standard hover popup frame that the member and channel cards use (`components::render_popup` through `renderer::hover_card`), with its title, meta and hint as content lines. The old bordered `popup_block` container, its border title, its border hint and its border scrollbar are removed. The desktop paints the terminal grid's popups, so this one change covers both UIs.
created_at: 2026-12-05T22:39:39Z
author: e1270a973d19e92e0bfb062e4e5472bfed1ab1def09086369cab2ab36c80a071
model: claude/claude-opus-5-5
machine: aura-rus502-e127
todos:
- id: start
  content: git_start_task; confirm with RUS494 that zui batch 9 is not in progress
  status: pending
- id: popup-scroll
  content: Add render_popup_scrolled with inner thumb to aura-ui-widgets popup.rs, export it, add widget tests
  status: pending
- id: hover-card
  content: Add hover_card::draw_scrolled and update hover_card docs
  status: pending
- id: context-popup
  content: 'Rewrite context_popup.rs on hover_card: heading, body, Click to open; delete popup_block frame, border hint and scrollbar'
  status: pending
- id: tests-terminal
  content: Rewrite renderer/tests/context_card.rs for the standard frame, content, scroll, hosted edges
  status: pending
- id: tests-desktop
  content: Extend desktop popups.rs context card test with hosted edge and CONTEXT heading asserts
  status: pending
- id: docs
  content: Update STYLEGUIDE Context card entry, hover card list, modals/context.rs docs
  status: pending
- id: ship
  content: Changelog entry, fmt/clippy/tests/check_file_size, git_ship
  status: pending
---

# Context hover card on the standard popup

Draw the context-ring hover card in the standard hover popup frame that the member and channel cards use (`components::render_popup` through `renderer::hover_card`), with its title, meta and hint as content lines. The old bordered `popup_block` container, its border title, its border hint and its border scrollbar are removed. The desktop paints the terminal grid's popups, so this one change covers both UIs.

## Todos

- [ ] git_start_task; confirm with RUS494 that zui batch 9 is not in progress
- [ ] Add render_popup_scrolled with inner thumb to aura-ui-widgets popup.rs, export it, add widget tests
- [ ] Add hover_card::draw_scrolled and update hover_card docs
- [ ] Rewrite context_popup.rs on hover_card: heading, body, Click to open; delete popup_block frame, border hint and scrollbar
- [ ] Rewrite renderer/tests/context_card.rs for the standard frame, content, scroll, hosted edges
- [ ] Extend desktop popups.rs context card test with hosted edge and CONTEXT heading asserts
- [ ] Update STYLEGUIDE Context card entry, hover card list, modals/context.rs docs
- [ ] Changelog entry, fmt/clippy/tests/check_file_size, git_ship

<!-- end of generated header: edit below -->

## How it works today

When the pointer is on the context ring, the terminal UI's `renderer/context_popup.rs` draws the card. It uses `popup_block` (the frame of the `/` and `@` menus): square corners, `CONTEXT` in the top border, the meta `◔ 25% of 200k` on the right of the top border, `click to open` in the bottom border, and a dialog-style scrollbar on the right border. The body comes from the CONTEXT panel's own `modals::context_lines`.

The member card and the channel agents-at-work card draw through `renderer/hover_card.rs::draw`, which calls `aura-ui-widgets` `components::render_popup`. That frame is a rounded `card_border` around `card_fill`, with a blank column inside each side. When the front end draws icons, the edges are the hosted `PopupEdge` characters, and the desktop paints them as one rounded outer border.

The desktop has no context card of its own. It paints whatever the grid's overlay holds (`paint/overlay.rs`), and its pointer and wheel handling goes through `tui.on_context_card` and the overlay areas. So if the terminal renderer moves the card onto `hover_card::draw`, the desktop gets the standard look too, hosted edges included. No desktop production code changes.

## The new card

The content is laid out the way the member card lays out its own: a heading line, then the body, then a trailing muted line, all inside the standard frame.

```text
╭──────────────────────────────────────────────────────────╮
│ CONTEXT  ◔ 25% of 200k                                   │
│                                                          │
│ USED  50.0k of 200k tokens, as the model counted them    │
│   ███▓▓▓▓▓▒▒▒░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░    │
│                                                          │
│ PARTS  measured from their text; messages are the rest   │
│   █ System prompt      3.0k   1.5%                       │
│   ░ Free space         150k  75.0%                       │
│                                                          │
│ PROJECT INSTRUCTIONS  in the system prompt               │
│   ~/repo/AGENTS.md                                 500   │
│                                                          │
│ Click to open                                            │
╰──────────────────────────────────────────────────────────╯
                                    ● Ready  💻 local  ◔ 25%
```

- **Heading:** `CONTEXT` in `text`, then two spaces and the panel's meta (`modals::context_meta`) in `muted`. Without a meta, `CONTEXT` stands alone. This copies the member card's heading, which puts the muted code next to the name.
- **Body:** a blank line, then `context_lines` at the panel's body width, unchanged. The card and the CONTEXT panel still match line for line.
- **Hint:** a blank line, then `Click to open` in `muted`. The standard popup has no border hint and no action slot, so the hint becomes the card's last content line. The behaviour does not change: a press on the ring or the card still opens the panel, through `context_panel.rs` and `mouse.rs`, which are untouched.
- **Placement:** this stays specific to the context card, as each hover card places itself. The card is right-aligned with the ring and stands on the row above it, kept within the Chat column. Its width is the panel's body width plus `hover_card::FRAME_COLUMNS`, never under `hover_card::MIN_WIDTH` (28, up from the old 24). The `card_columns` and `card_rows` helpers and their tests stay. Their frame constants now come from `hover_card`.

## A small extension to the standard popup: scrolling

The context card is the only card that can be taller than the room it has, and its wheel scrolling has to keep working. The desktop test `the_context_card_is_a_popup_that_keeps_the_pointer_and_the_wheel` covers this. So the standard popup is extended rather than forked:

- In `aura-ui-widgets/src/components/popup.rs`, add `render_popup_scrolled(frame, area, lines, first, hosted, theme)`. It draws the lines from index `first`. When there are more lines than rows, it draws a thumb `┃` in `muted` in the blank column inside the right border, sized and placed with ratatui's `Scrollbar` and no track. The border itself stays the popup's edge characters, so the desktop's hosted border painting is unaffected.
- `render_popup` becomes `render_popup_scrolled(..., 0, ...)`. Existing cards cut their lines to fit before drawing, so nothing changes for them.
- Export it from `components/mod.rs`. Add `hover_card::draw_scrolled(frame, area, lines, first, app, theme)` beside `draw`.
- Add widget tests: a scrolled popup shows lines from `first`, and the thumb sits in the inner right column only when the lines overflow. An unscrolled popup that fits has no thumb.

## Code to remove

In `context_popup.rs`, these go: the `popup_block` frame, `Padding`, the border title and meta, `HINT` in the border, the local `MIN_WIDTH`, `FRAME_COLUMNS` and `FRAME_ROWS`, and the private `scrollbar` function. `render` builds heading + body + hint, computes `max_scroll` from the total lines and the inner rows, and calls `hover_card::draw_scrolled`. It still returns `(area, max_scroll)` for `app.set_context_card`. `popup_block` itself stays, because the `/` and `@` menus still use it.

`modals::context::TITLE` stays as the panel's title, and the card's heading uses it too. The re-export `CONTEXT_TITLE` in `modals/mod.rs` stays.

## Docs

- Update the doc comments of `context_popup.rs`, `hover_card.rs` (it now lists the context card as a user and mentions `draw_scrolled`), `components/popup.rs` (users, and the scroll thumb) and `modals/context.rs` (the card shows the same lines under its own heading).
- Rewrite the **Context card** entry and its diagram in `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 1243). Add the context card to the sentence near line 761 that lists the hover cards sharing one popup component.

## Tests

`crates/ui/aura-ui-terminal/src/renderer/tests/context_card.rs` is rewritten around the new frame:

- A helper `card(app, buffer)` finds the card through `app.overlay().areas()` instead of `┌ CONTEXT`. It reads the lines one column in from each border, reads the corners, and keeps `boxed` for the CONTEXT panel modal.
- **Opening on hover:** the card opens on the ring and has `╭`/`╰` corners. Its first line is `CONTEXT  ◔ 25% of 200k` and its last is `Click to open`. It contains no `click to open ┘` border hint and no `┌ CONTEXT` box. The USED line and every part row with its tokens and share are there. It stands on the ring's row and is right-aligned with it, and it closes when the pointer moves away.
- **Same as the panel:** the card's body (its lines without the heading, the hint and their blank lines) equals the panel's lines, AGENTS.md included. The card is two columns wider than the panel's body width less the modal's chrome, as asserted today. Implementation adjusts this to the frame arithmetic.
- **Stays open, scrolls, opens the panel:** on a 14-row screen there is a `┃` thumb in the inner right column. The wheel scrolls the first line and back. A press opens `Dialog::Context`.
- **Front end that draws rings and icons:** the card is in the overlay. With `front_end_draws_icons`, its top-left cell is `PopupEdge::TopLeft.hosted()`. This is the frame the desktop paints.

In the desktop test `crates/surface/aura-desktop/src/shell/pointer/tests/popups.rs` (`the_context_card_is_a_popup_that_keeps_the_pointer_and_the_wheel`), add two assertions. The shown cell at the card's top-left is `PopupEdge::TopLeft.hosted()`, and the card's first inner row says `CONTEXT`. The file is 408 lines, which leaves room.

## Coordination and shipping

`context_popup.rs`, `context_indicator.rs` and `components/popup.rs` are on RUS494's zui batch 9 list, in the desktop's `tests/it/zui_only/allowlist.rs`. RUS494 has merged batch 3, and no batch 9 branch exists on origin. I messaged RUS494 before building. If RUS494 says batch 9 is in progress, I'll pause and rebase onto it. Otherwise I'll go ahead. The allowlist entries stay as they are, because these files still draw with ratatui and remain batch 9 work.

Build on a fresh branch from `git_start_task`. Add `repos/aura-harness/changelog.d/<branch-suffix>.md` under `### Context card uses the standard hover popup`, with a `Changed` note. Then run the gates from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-widgets -p aura-ui-terminal`
- `cargo test -p aura-desktop context_card`
- `bash scripts/check_file_size.sh`

Then `git_ship`.

## Decisions

- **Hint:** "click to open" becomes a muted last content line, `Click to open`, because the standard popup has no hint or action slot. The press behaviour does not change.
- **Scrolling:** kept by extending the standard popup (`render_popup_scrolled` with an inner thumb), not by cutting the content. The heading and hint scroll with the body rather than being pinned. Pinning them would need a second region inside the popup, and the card fits without scrolling on ordinary screens.
- **Width:** the card keeps the panel's body width so the bar and table read the same as in the panel. It is not capped at the 48-column `hover_card::MAX_WIDTH`.
