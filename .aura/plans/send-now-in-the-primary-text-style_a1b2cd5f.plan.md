---
name: Send Now in the primary text style
overview: Draw the queued message's "Send Now" words in the list's first tier (list_primary, the content face) instead of the muted terminal-face button text. Its icon, padding, hover fill and click stay as they are, in the desktop app and the terminal UI.
created_at: 2026-12-06T03:16:50Z
author: e7eda5017b3efd956315bc5988d8f2759fc6297a2f5c02a43ac38b02735e304a
model: claude/claude-opus-5-5
machine: aura-rus558-e7ed
todos:
- id: start
  content: git_start_task for the Send Now text style fix
  status: pending
- id: terminal
  content: Split Send Now's words into a list_primary CONTENT_MARK span in queue_panel/actions.rs
  status: pending
- id: desktop
  content: Let text_button_at accept content-run cells; pass content to Found::of
  status: pending
- id: tests
  content: Add queue_panel/tests/send_now.rs and desktop buttons tests for a content-label button
  status: pending
- id: docs
  content: Update design-system.md, STYLEGUIDE.md and add the changelog entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests and file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Send Now in the primary text style

Draw the queued message's "Send Now" words in the list's first tier (list_primary, the content face) instead of the muted terminal-face button text. Its icon, padding, hover fill and click stay as they are, in the desktop app and the terminal UI.

## Todos

- [ ] git_start_task for the Send Now text style fix
- [ ] Split Send Now's words into a list_primary CONTENT_MARK span in queue_panel/actions.rs
- [ ] Let text_button_at accept content-run cells; pass content to Found::of
- [ ] Add queue_panel/tests/send_now.rs and desktop buttons tests for a content-label button
- [ ] Update design-system.md, STYLEGUIDE.md and add the changelog entry
- [ ] Run fmt, clippy -D warnings, crate tests and file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The queue panel's actions are drawn by `crates/ui/aura-ui-terminal/src/renderer/queue_panel/actions.rs`. `send_now()` is a small `Button` with `ButtonContent::IconLabel(Icon::Send, "Send Now")`. `action_spans` writes it as one span, `button.span(theme, hosted, base)`. That span has the button's look: `muted` at rest, which is the design system's `button_text` role. Every cell also carries the text-button mark (`Button::mark`, green 3) in its underline colour.

In the desktop (`crates/surface/aura-desktop/src/paint/brush/`), a cell is drawn in the proportional content face only when it sits in a content run. The terminal UI records those runs from cells marked `CONTENT_MARK` (`app/prose.rs::content_runs_in`). Send Now's cells carry the button mark, so they are never content. They are painted monospace (`Family::Mono`) in muted gray. That is the "terminal text" look: the same gray and face as `terminal_text`. The headline beside it is drawn with `as_content` (`list_primary`, content face), the design system's `item_text`. Send Now should use that style too.

The two marks share one slot, the cell's underline colour. The desktop's `buttons::text_button_at` finds a text button only when every one of its cells carries its mark. If the label cells get `CONTENT_MARK` instead, the desktop would stop finding the button and lose its rounded hover box. So this fix needs a small change on each side.

## Terminal UI change (shared by both front ends)

In `actions.rs`:

- Add `const SEND_LABEL: &str = "Send Now"` and use it in `send_now()`.
- Add `content_words(button: Span, words: &str, fg: Color) -> Vec<Span>`. It splits the button's span at `rsplit_once(words)` into three spans: the leading padding, icon and gap with the button's own style and mark; the words in `fg` with `underline_color(CONTENT_MARK)`; and the trailing padding with the button's style. If the words aren't found, it returns the span unchanged. It does no indexing, so it cannot panic.
- `action_spans` returns a `Vec<Span<'static>>` instead of `[Span; 4]`. Its caller, `first.extend(...)` in `queue_panel/mod.rs`, accepts either unchanged. The words take `theme.colors.list_primary`, or `on_selection` when the row is selected and Send Now isn't hovered, matching the selected-row override the other actions already get. The icon keeps the button's colour: `muted` at rest and `list_primary` when lit, following the design system's `icon_color` rule.
- `action_rects`, `SEND_WIDTH` and `ACTIONS_WIDTH` don't change, so the hit areas, hover parts and click (`QueuePart::SendNow` → `UiEvent::SendQueuedItemNow`) stay the same, and so do the text goldens.

In a terminal, `CONTENT_MARK` is cleared after the runs are recorded. The terminal therefore shows the same characters, with the words in `list_primary` instead of `muted`. This fixes the terminal's version of the mismatch.

## Desktop change

In `crates/surface/aura-desktop/src/paint/brush/buttons.rs`, a text button may have its words in content runs. Once the runs are taken, those cells carry no mark.

- `Found::of` gets the row's content runs as one more argument and passes them to `find_text` / `text_button_at`. Its one caller is `Brush::piece` in `brush/mod.rs`, which already has `content`.
- In `text_button_at`, the `whole` check accepts a cell that carries the same mark or sits in a content run (`super::is_content`). The button is still found by its first glyph, the marked icon, so its hover box, which has the icon square's height and rounded corners, is unchanged.
- `Found::hidden` already gives every button cell the fill around it. The label run therefore sits on one background, `grid_content` keeps it, and `content_run` sets it in the proportional face. The monospace `cells` pass skips content columns, as it already does.
- Update the module doc comment to say a text button's words may be content.

## Tests

- New `crates/ui/aura-ui-terminal/src/renderer/queue_panel/tests/send_now.rs`, added as `mod send_now;` in `tests/mod.rs`. It covers these cases:
  - For a row hovered on its text, and for Send Now itself hovered, hosted and not, every cell of `Send Now` has fg `list_primary`, and the icon cell keeps the button's colour (`send_now().style(&theme).fg` at rest).
  - With `set_host_icons(true)`, `app.content_runs()` has a run exactly over `Send Now` (x at `S`, width 8), and the icon cell still carries `text_button_mark`.
  - On a keyboard-selected row, the words take `on_selection`.
- In `crates/surface/aura-desktop/src/paint/brush/buttons/tests.rs`, add a `paint` variant that takes content runs. Two new tests use a labelled Copy button with its label cells unmarked and given as a content run:
  - Lit, it still paints exactly one fill, `SIDE` tall with `ICON_BUTTON_RADIUS` corners, across its cells. Its words are drawn, and they differ from the monospace version, the same check as `paint/bands/tests.rs`.
  - At rest, it has no fill.
- The existing tests still cover the rest: the queue panel's text goldens and hover tests, `queue_panel_tests/mouse.rs` for the click, and the desktop's `queue_hover_steady.rs`.

## Docs and changelog

- `docs/design-system.md` (the "A queued message's actions" bullet, around line 972) will say that Send Now's words are `item_text` (`list_primary`, content face), while its icon and padding are the button's.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around line 1605) will correct the stale `Send Now ⏎` to `→ Send Now` and mention the words' tier.
- Add `repos/aura-harness/changelog.d/message-queue-send-now-in-primary-text-rus558.md` with a Changed entry.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-ui-widgets -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal queue_panel`
- `cargo test -p aura-desktop buttons`
- `cargo test -p aura-desktop queue_`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`. The change stays inside `actions.rs` and the desktop button finder, so it should not collide with RUS535's right-click menu work on the queue.
