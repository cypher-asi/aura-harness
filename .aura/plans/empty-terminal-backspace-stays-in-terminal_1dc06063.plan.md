---
name: Empty terminal Backspace stays in terminal
overview: Stop Backspace on an empty TERMINAL prompt from switching the chat panel back to CHAT, in the terminal UI and therefore the desktop app, and cover it with tests in both crates.
created_at: 2026-12-06T05:25:34Z
author: 8e2f1f74fd7f81c638093b02f12a410e6ae4ac23682be8b2ca27a57c47d2fe00
model: claude/claude-opus-5-5
machine: aura-rus597-8e2f
todos:
- id: fix
  content: Drop the empty-Backspace clause from toggle_terminal_mode and update its doc
  status: pending
- id: tui-tests
  content: Replace the old TUI test with Backspace-stays and Esc-leaves tests, plus a member-chat case
  status: pending
- id: desktop-test
  content: 'Add a desktop test: Backspace and IME \u{8} on an empty TERMINAL prompt keep the tab'
  status: pending
- id: changelog
  content: Write changelog.d/empty-terminal-backspace-stays-in-termin-rus597.md
  status: pending
- id: checks
  content: Run fmt, clippy, tests for aura-ui-terminal and aura-desktop, and the file-size check
  status: pending
- id: ship
  content: Merge main (after q1279 if landed), resolve conflicts and git_ship
  status: pending
---

# Empty terminal Backspace stays in terminal

Stop Backspace on an empty TERMINAL prompt from switching the chat panel back to CHAT, in the terminal UI and therefore the desktop app, and cover it with tests in both crates.

## Todos

- [ ] Drop the empty-Backspace clause from toggle_terminal_mode and update its doc
- [ ] Replace the old TUI test with Backspace-stays and Esc-leaves tests, plus a member-chat case
- [ ] Add a desktop test: Backspace and IME \u{8} on an empty TERMINAL prompt keep the tab
- [ ] Write changelog.d/empty-terminal-backspace-stays-in-termin-rus597.md
- [ ] Run fmt, clippy, tests for aura-ui-terminal and aura-desktop, and the file-size check
- [ ] Merge main (after q1279 if landed), resolve conflicts and git_ship

<!-- end of generated header: edit below -->

## How it works today

The TERMINAL tab is not a PTY: its prompt is the shared input line drawn inline in the chat panel, and Enter runs the line as a shell command (`run_terminal_command` in `crates/ui/aura-ui-terminal/src/app/keys/chat.rs`). The desktop app has no key handling of its own for this. `crates/surface/aura-desktop/src/shell/keys.rs` turns every window key, and the `\u{8}` an input method commits, into a crossterm `KeyEvent` and hands it to the TUI's `handle_key`. So one place decides the behaviour for both front ends.

That place is `toggle_terminal_mode` in `crates/ui/aura-ui-terminal/src/app/keys/normal.rs`. Its `leaving` condition is Esc, or Backspace while `self.input.text` is empty, and either switches to `ChatTab::Chat`. That Backspace clause is the bug. It holds in an agent's chat, a channel's and a member's chat alike, since they all share this path.

## The change

- Remove the Backspace clause from `leaving` in `toggle_terminal_mode`, so only Esc leaves. Backspace then falls through to `handle_chat_key` and `edit_input`, which deletes the character (or word, with Ctrl/Alt) before the cursor, or does nothing on an empty line. That is what a terminal backspace does here, since there is no running program reading keys.
- Update the doc comment on `toggle_terminal_mode` to say `$` on an empty line opens TERMINAL and Esc goes back to CHAT.
- Leave the SWARM rule in `keys/hidden_input.rs` alone: there Backspace only brings the hidden input box back on SWARM, and `input_hidden` excludes TERMINAL.

## Chat side decision

The chat side has no matching empty-Backspace shortcut. Its only keyboard shortcut into TERMINAL is `$` on an empty line. **Decision: keep `$`.** It is a deliberate open gesture, not an accidental one like deleting past the start of a line. The views stay consistent. Each has one key that opens or closes TERMINAL (`$` to open, Esc to close). Shift+Left/Right and the tab headers switch either way. Backspace never switches views from either side.

## Tests

- In `crates/ui/aura-ui-terminal/src/app/tests/commands_and_shell.rs`, replace `test_backspace_on_empty_line_or_esc_leaves_terminal_prompt`. The new `test_backspace_on_an_empty_terminal_line_stays_in_the_terminal` opens TERMINAL with `$`, types `l` and presses Backspace twice, then Ctrl+Backspace. It asserts that the line is empty, that `input_is_command()` and `terminal_pane()` still hold, and that `chat_tab()` is still `ChatTab::Terminal`. A second test, `test_esc_leaves_the_terminal_prompt`, keeps the Esc half of the old test, including that the draft `l` survives.
- In the same file, add a member-chat case: open a channel member with `app_in_channel` and `open_channel_member(1)`, select `PaneTab::Chat(ChatTab::Terminal)` and press Backspace on the empty line. It asserts that the tab stays TERMINAL and the member's chat stays open. If the helpers are private to their module, place this test in `channel_member_chat_edges.rs` instead.
- In `crates/surface/aura-desktop/src/shell/window/ime/tests/states.rs`, add `backspace_on_an_empty_terminal_prompt_stays_in_the_terminal`. It uses the existing `terminal()` stage, presses `NamedKey::Backspace` and commits `\u{8}` through the input method. It asserts that `chat_tab()` is still `ChatTab::Terminal` and the input is empty.
- Keep every touched file under the 500-line limit. `commands_and_shell.rs` is at 413 lines; if it gets close to the limit, put the new TUI tests in a new `tests/terminal_backspace.rs` module, registered in `tests/mod.rs`.

## Changelog, checks and landing

- Add `repos/aura-harness/changelog.d/empty-terminal-backspace-stays-in-termin-rus597.md` with a short `##### Fixed` entry. It notes that Backspace on an empty TERMINAL prompt no longer switches to CHAT, and that Esc, Shift+Left/Right and the tab headers still switch.
- From `repos/aura-harness`, run `cargo fmt --all`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`. Also run `bash scripts/check_file_size.sh`.
- RUS582's q1279 touches the same input handling. Before shipping, check whether it has landed on `origin/main`. `git_ship` pulls main in either way. If the queue reports a conflict in `keys/normal.rs` or the tests, resolve it so that the Backspace clause stays gone, and ship again.
