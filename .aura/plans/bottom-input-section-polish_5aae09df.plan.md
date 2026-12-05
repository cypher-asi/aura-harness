---
name: Bottom input section polish
overview: 'Tidy the footer under the chat input: the thinking level reads "high", call counts get thousands separators, the "local" switch and the context ring light like icon buttons, and Claude model labels drop the "Claude " prefix.'
created_at: 2026-12-04T17:54:22Z
author: 09b7f7376a30e33e923e7544fb33c4068b80c76f0139c9f7056ce87d37e9da0b
model: claude/claude-opus-5-5
machine: aura-rus373-09b7
todos:
- id: start
  content: git_start_task bottom-input-section-polish
  status: pending
- id: format-helpers
  content: Add format_count and short_model_label to aura-ui format.rs with table tests
  status: pending
- id: footer-text
  content: 'Footer: bare thinking level, short model label, format_count on calls; update docs comments'
  status: pending
- id: counts-elsewhere
  content: Use format_count in cost_report, flow_timeline, paste.rs and turn_calls ×n
  status: pending
- id: button-mark
  content: Button::boxed, text_button_mark/width, mark_text_button, clear both marks, tests
  status: pending
- id: desktop-box
  content: Desktop button_box/fill_button; text-button runs in brush/buttons.rs with tests
  status: pending
- id: switch-ring
  content: Mark the placement switch; pad context ring hit area and desktop fill; tests
  status: pending
- id: docs-changelog
  content: Update design-system.md and add changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, tests, file-size script, then git_ship
  status: pending
---

# Bottom input section polish

Tidy the footer under the chat input: the thinking level reads "high", call counts get thousands separators, the "local" switch and the context ring light like icon buttons, and Claude model labels drop the "Claude " prefix.

## Todos

- [ ] git_start_task bottom-input-section-polish
- [ ] Add format_count and short_model_label to aura-ui format.rs with table tests
- [ ] Footer: bare thinking level, short model label, format_count on calls; update docs comments
- [ ] Use format_count in cost_report, flow_timeline, paste.rs and turn_calls ×n
- [ ] Button::boxed, text_button_mark/width, mark_text_button, clear both marks, tests
- [ ] Desktop button_box/fill_button; text-button runs in brush/buttons.rs with tests
- [ ] Mark the placement switch; pad context ring hit area and desktop fill; tests
- [ ] Update design-system.md and add changelog fragment
- [ ] fmt, clippy -D warnings, tests, file-size script, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The bottom input section is the terminal UI's footer row under the input box (`crates/ui/aura-ui-terminal/src/renderer/hud/mod.rs`, `render_footer`). The desktop app paints that row's cells. The row reads, from left to right: the model label (`app_header::model_indicator_spans`), the thinking level (`app_header::thinking_indicator_spans`, `format!("{level} thinking")`), the usage stats (`status_parts`, which writes `format!("{} call{plural}", stats.calls)`), the status, the placement switch "local" (`renderer/host_tab/mod.rs` `split_footer`), and the context ring (`renderer/context_indicator.rs`, which the desktop draws itself in `aura-desktop/src/context.rs`).

Hovering works differently for each kind of button. Icon buttons mark their cells (`Button::mark`, an underline colour no theme uses), and the desktop paints them as a rounded `icon_button_side` square, 28 px tall at the default font, with corners of `ICON_BUTTON_RADIUS` (`aura-desktop/src/paint/brush/buttons.rs`). The placement switch only sets `surface_hover` on its cells, so it lights as a flat rectangle one cell (18 px) tall. The desktop's context ring hover is a flat wash in a different colour, `bg.mix(fg, 0.14)`, over only its own cells.

RUS370's header work, which also covers text buttons like "+3 more", is not on main. I have sent RUS370 the API below so it can reuse it.

## 1. Thinking level without "thinking"

- In `thinking_indicator_spans`, return the bare level: `high`, `low`, `off`, or `auto` when no level is pinned. Update its doc comment and the footer diagrams in `hud/mod.rs`, `context_indicator.rs`, `shell/mod.rs` and `shell/dock.rs` (both of them, under `renderer` and under `app`).
- The chat reply's own footer in `aura-app/src/turn_calls` ("claude-opus-5-5 ×28 · high thinking") is not part of the input section, so it stays as it is.

## 2. Thousands separators through one helper

- Add `pub fn format_count(n: u64) -> String` to `crates/ui/aura-ui/src/format.rs`, next to `format_tokens`. It turns `1234567` into `1,234,567`. The digit grouping is the one `app/paste.rs` already has.
- Use it for the footer's call count (`push_usage_parts`), both counts in `/cost` (`Hud::cost_report`: calls, and calls with no known price), the flow timeline's turns and calls (`renderer/flow_timeline.rs` `row_line`), and the per-model `×n` in the reply footer (`aura-app/src/turn_calls/mod.rs`).
- Remove the private `thousands` in `app/paste.rs` and call `format_count` there instead.
- Write table-driven tests in `aura-ui/src/format/tests.rs` for 0, 999, 1,000, 1,234,567 and `u64::MAX`.

## 3. Text buttons that light like icon buttons

This is a shared, opt-in style, so any text button can use it: the footer's two buttons now, and "+3 more" later.

- In `crates/ui/aura-ui-widgets/src/components/button.rs`:
  - Add a `boxed: bool` field and a `Button::boxed()` builder. A boxed button that shows words, at size Small or Large, marks every cell with a text-button mark: the underline colour `Rgb(0, 3, width)`. No other mark uses that green value: content and shimmer use 1, icon buttons use 2.
  - Add `text_button_mark(width)`, `text_button_width(cell)` and `mark_text_button(buffer, rect)`. The last one is for things that are not drawn as a `Button`.
  - `clear_icon_button_marks` also clears the new mark, so a terminal shows plain cells.
  - Re-export the new functions from `components/mod.rs`.
  - Icon button marks do not change.
- In `aura-desktop/src/shapes/icon.rs`, add `button_box(metrics, (left, right), top)`, which is `button_side` tall and centred on the row, and `fill_button(out, rect, color)`, which uses `fill_round` with `ICON_BUTTON_RADIUS`. Icon buttons, text buttons and the context ring all use these, so they share one height and one radius.
- In `aura-desktop/src/paint/brush/buttons.rs`, extend `find` so it also finds text-button runs. A run is a cell with the mark whose `width` cells all carry the same mark.
  - `hidden` gives a text button's cells the fill around them but keeps their glyphs.
  - A lit text button gets `fill_button` across its columns, in the lit cell's colour (`surface_hover`, as for icon buttons). A button at rest gets no fill.
  - The box is the same height whether the button is at rest or lit.
- The placement switch: `split_footer` calls `mark_text_button` on `switch_button(rect)`, the label plus one column on each side, before it draws the label.
- The context ring:
  - Pad its area by the same one column on each side. Rename `switch_button` to a shared `padded_button(rect)` in `app/host_tab/switch.rs`, or keep both names pointing at one function.
  - Record the padded area as the ring's hit area, so hover and click match the switch.
  - The terminal's `render_ring` lights the padded cells.
  - The desktop's `context::paint` replaces its wash with `fill_button(button_box(...), palette.hover)` over the padded columns.
  - The popup anchor stays on the ring's own cells.
- Update `docs/design-system.md` (Button section and token table) to describe boxed text buttons.

## 4. Model label without "Claude "

- Add `pub fn short_model_label(label: &str) -> &str` to `aura-ui/src/format.rs`. It drops a leading `claude ` in any case and keeps the rest unchanged:
  - "Claude Opus 5.5" becomes "Opus 5.5".
  - "claude opus 5.5" becomes "opus 5.5".
  - "Claude" alone, "claude-opus-5-5", "Claudette x" and "GPT-5" stay as they are.
- Apply it in `model_indicator_spans` to `ModelOptionView::label`. The fallback to the raw model id, model ids, catalog labels and API values do not change.
- Add table tests next to `format_count`'s.

## Tests and checks

- `aura-ui-widgets` button tests:
  - A boxed text button carries its width mark.
  - An unboxed one carries none.
  - Icon marks do not change.
  - A button wider than 255 columns carries no mark.
  - Clearing the marks removes the text mark.
  - `mark_text_button` marks a rect.
- Desktop `buttons/tests.rs`:
  - A lit boxed text button is one rounded quad, `button_side` tall, centred on the row, across its columns.
  - At rest it has no fill.
  - Its glyphs are still drawn.
- Desktop `context.rs` test: the hovered ring's fill is `button_side` tall in `palette.hover`.
- Terminal renderer tests: update `status_and_columns.rs` ("qwen3:4b · auto", "high"), `sign_ins.rs` ("Haiku 4.5 · auto", "2 calls"), and add a footer case for "1,234 calls" and one checking that the switch's cells carry the text mark.
- Run from `repos/aura-harness`:
  - `cargo fmt --all`
  - `cargo clippy -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop -p aura-app --all-targets -- -D warnings`
  - `cargo test` for those crates
  - `bash scripts/check_file_size.sh`
- Add `repos/aura-harness/changelog.d/bottom-input-section-polish-rus373.md` with a `###` title and a `##### Changed` list, then `git_ship`.

## Decisions

- **The boxed style is opt-in (`Button::boxed()`), not the default for every text button.** This keeps the change to the input section, as asked, and leaves the HOST, queue and chat-header buttons alone. Switching it on everywhere later is a one-line change in `Button::mark`.
- **The model prefix is stripped with its case kept.** The catalog's "Claude Opus 5.5" shows as "Opus 5.5". Nothing is lowercased.
- **Unpinned thinking reads "auto".**
- **The reply footer's "high thinking" stays.** It is outside the input section.

## What could go wrong

- A label that is shimmering (a placement move that just landed) overwrites the mark on its cells. That button then falls back to plain lit cells for the second or so the sweep runs.
- If RUS370 lands its own text-button mechanism first, the merge queue will flag the overlap in `button.rs` and `buttons.rs`. I will then move to its names.
