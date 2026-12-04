---
name: Stop button only in Chat, not Terminal
overview: Hide the input's stop button whenever the chat panel is on its TERMINAL tab, so the prompt uses the full row there, while the CHAT tab keeps showing it and it still cancels the run.
created_at: 2026-12-04T06:36:21Z
author: 214a782fc69b2a351d050feb4f5b83d2fd4033d4fb4993eb20bad9fa84964df7
model: claude/claude-opus-5-5
machine: aura-rus338-214a
todos:
- id: branch
  content: git_start_task for the stop button change
  status: pending
- id: guard
  content: Return None from stop_button_x on the TERMINAL tab and update its docs
  status: pending
- id: styleguide
  content: Update STYLEGUIDE.md Terminal entry and input module doc
  status: pending
- id: tests
  content: Update terminal_pane test and add chat/terminal stop button test
  status: pending
- id: changelog
  content: Add changelog.d entry
  status: pending
- id: verify
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check
  status: pending
- id: ship
  content: git_ship; rebase onto RUS330 if the queue flags a conflict
  status: pending
---

# Stop button only in Chat, not Terminal

Hide the input's stop button whenever the chat panel is on its TERMINAL tab, so the prompt uses the full row there, while the CHAT tab keeps showing it and it still cancels the run.

## Todos

- [ ] git_start_task for the stop button change
- [ ] Return None from stop_button_x on the TERMINAL tab and update its docs
- [ ] Update STYLEGUIDE.md Terminal entry and input module doc
- [ ] Update terminal_pane test and add chat/terminal stop button test
- [ ] Add changelog.d entry
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file size check
- [ ] git_ship; rebase onto RUS330 if the queue flags a conflict

<!-- end of generated header: edit below -->

## How it works today

The desktop app doesn't draw the stop button itself. It shows the shared terminal UI's `App` from `aura-ui-terminal`, and the button lives in the grid cells next to the input. The decision is made in one place: `stop_button_x` in `crates/ui/aura-ui-terminal/src/renderer/input/mod.rs`. It returns a column whenever the agent on screen is busy and the box has room. Both ways of drawing the input use it: the boxed input under the CHAT panel, and the inline prompt that `render_inline` draws inside the TERMINAL tab. So the button shows in both tabs. The `STYLEGUIDE.md` Terminal entry describes this on purpose ("While a command runs, `■ Stop` sits at the prompt row's right end"), and `test_pane_shows_the_running_command_and_the_prompt_under_it` checks for it.

The same `App` and the same CHAT/TERMINAL switch (`ChatTab`, `chat_tabs/mod.rs`) serve task and agent runs, open channels (`CHANNEL_CHAT_TABS`) and channel members. One check therefore covers every place the switch appears.

## The change

- In `stop_button_x`, return `None` when `app.chat_tab() == ChatTab::Terminal`, next to the existing `is_busy` and `no_agent_on_screen` early return. Say why in the doc comment: the stop button belongs to the CHAT tab only, and Ctrl+C still stops a running command in the terminal.
- That's enough for the "no empty gap" requirement. `text_right` already falls back to the full right edge when `stop_x` is `None`, so the typed text wraps at full width (`Shape::width`) and `input_rows` sizes the input the same way. `InputDrawn::stop` becomes `None`, so `set_input_stop_area(None)` clears the hit target, and `click_stop_button` in `app/mouse.rs` can't fire on empty cells.
- Switching back to CHAT recomputes `stop_x` on the next frame, so the button comes back and clicking it still sends `UiEvent::Cancel`. That click path is already covered by `clicking_the_stop_button_cancels_the_turn`, so it doesn't change.
- Update the docs that describe the old behaviour. The module doc in `renderer/input/mod.rs` gets "not in the terminal". The `STYLEGUIDE.md` Terminal entry changes to say no stop button shows there, the prompt takes the full row, and Ctrl+C stops a running command.

I'm keeping the button's look, label and size exactly as they are, because RUS330 is changing those (dropping the "Stop" text and making icon buttons square). New test assertions use `input_stop_area()` and the wrap width, not the `"■ Stop"` text, so they still hold after RUS330's change.

## Tests

The tests go in `crates/ui/aura-ui-terminal/src/renderer/tests/terminal_pane.rs` (127 lines, so well under the 500-line limit).

- Change `test_pane_shows_the_running_command_and_the_prompt_under_it`: while `sleep 5` runs, the prompt row has no stop glyph and `app.input_stop_area()` is `None`.
- Add `test_stop_button_shows_in_chat_and_not_in_terminal`. With `app_with_model(None)`, select `PaneTab::Chat(ChatTab::Terminal)` while idle, render, and record `app.areas.input_wrap`. Go back to Chat and `submit_message(.., "hi")`. Render and assert `input_stop_area()` is `Some`. Select Terminal, render, and assert the stop area is `None` and the wrap width equals the idle terminal width (no gap). Select Chat again, render, and assert the button is back. Each tab switch is followed by an `assert_eq!` on `chat_tab()`, so a refused switch fails loudly.
- Add a fix-proof check: without the guard, the new test fails on the Terminal step.

## Shipping

- Add a changelog entry at `repos/aura-harness/changelog.d/stop-button-only-in-chat-not-terminal-rus338.md` (heading plus a `##### Changed` bullet).
- Run these from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, and `cargo test -p aura-desktop`. The desktop tests matter because their snapshot tests show the TERMINAL tab. Also run `bash scripts/check_file_size.sh`.
- Ship with `git_ship`. If the queue reports a conflict with RUS330's stop-button work (most likely in `renderer/input/mod.rs` or the `terminal_pane.rs` assertion), pull main, rebase onto it, keep both changes and ship again.

## What could go wrong

- Some other test may rely on the button showing while on TERMINAL. The search found only the `terminal_pane.rs` one. Any others turn up in the test run and get updated the same way.
- A view over the terminal (a detail view, a benchmark) brings the boxed input back while the tab is still TERMINAL. With this guard the button stays hidden there too. That fits "only in the main Chat view".
