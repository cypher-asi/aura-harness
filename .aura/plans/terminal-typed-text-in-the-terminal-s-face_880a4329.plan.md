---
name: Terminal typed text in the terminal's face
overview: In the desktop app, text typed at the TERMINAL tab's prompt is drawn in the chat's prose face (Inter, 1.1x size, chat text colour), while the prompt and the commands and output above it are drawn by the grid's brush in Geist Mono at the grid size. The App will tag its hosted input with the face it belongs to, and the desktop will set terminal input in the same face, size and default ink the brush uses for terminal output.
created_at: 2026-12-06T03:56:43Z
author: 7225de11ad04705150b2decc8581f5d7922be1ed65255c64f1b65baf7e229932
model: claude/claude-opus-5-5
machine: aura-rus572-7225
todos:
- id: branch
  content: Start a fresh branch with git_start_task
  status: pending
- id: face-enum
  content: Add InputFace and HostedInput.face in aura-ui-terminal view/chat/input.rs; set it in renderer/input/native.rs
  status: pending
- id: ui-test
  content: 'Test in host_chat/input_tests.rs: CHAT hands over Prose, TERMINAL hands over Terminal'
  status: pending
- id: typed-look
  content: Add TypedLook::of in aura-desktop chat/look.rs with unit tests tying Terminal to the brush's face, size and ink
  status: pending
- id: paint
  content: Use TypedLook in chat/input.rs paint_row and lay for spans, placeholder and metrics
  status: pending
- id: desktop-test
  content: 'Add states.rs test: typed text at the terminal prompt spans exactly its cells'
  status: pending
- id: docs
  content: Update decision 26 and add decision 28 in docs/desktop-native-chat.md; add changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, both crates' tests and the file-size check
  status: pending
- id: ship
  content: Ship through the merge queue with git_ship
  status: pending
---

# Terminal typed text in the terminal's face

In the desktop app, text typed at the TERMINAL tab's prompt is drawn in the chat's prose face (Inter, 1.1x size, chat text colour), while the prompt and the commands and output above it are drawn by the grid's brush in Geist Mono at the grid size. The App will tag its hosted input with the face it belongs to, and the desktop will set terminal input in the same face, size and default ink the brush uses for terminal output.

## Todos

- [ ] Start a fresh branch with git_start_task
- [ ] Add InputFace and HostedInput.face in aura-ui-terminal view/chat/input.rs; set it in renderer/input/native.rs
- [ ] Test in host_chat/input_tests.rs: CHAT hands over Prose, TERMINAL hands over Terminal
- [ ] Add TypedLook::of in aura-desktop chat/look.rs with unit tests tying Terminal to the brush's face, size and ink
- [ ] Use TypedLook in chat/input.rs paint_row and lay for spans, placeholder and metrics
- [ ] Add states.rs test: typed text at the terminal prompt spans exactly its cells
- [ ] Update decision 26 and add decision 28 in docs/desktop-native-chat.md; add changelog.d entry
- [ ] Run fmt, clippy -D warnings, both crates' tests and the file-size check
- [ ] Ship through the merge queue with git_ship

<!-- end of generated header: edit below -->

## What is wrong today

The desktop app has one place where the user types into a terminal: the chat panel's **TERMINAL** tab. The prompt sits inline under the command output, or in the input box when the tab keeps the box. Since decision 26 of `docs/desktop-native-chat.md`, the App hands the typed text over as a `HostedInput` (`aura-ui-terminal/src/renderer/input/native.rs`). The desktop paints it in `aura-desktop/src/chat/input.rs::paint_row`, which always uses `SANS` at `Spacing::prose` (Inter at 1.1 em) with `colors.text` as the default ink.

Everything else in that pane goes through the grid's brush. That covers the `[u@h d]$` prompt cells, the echoed commands and their output (`Element::Mono` rows, via `paint::paint_cells`). The brush draws in `Family::Mono` (Geist Mono) at `metrics.font_size`, one glyph per cell, with `palette.fg` as the default ink. So typed text changes font, size and default colour the moment it leaves the prompt. The doc even names this as an open follow-up ("a monospace face for shell commands is a possible follow-up").

I checked the other candidates and none of them apply. The pure terminal UI draws everything in cells, so the typed text there is already in the terminal's own font. The token colours (`command_spans`) are the same for the live line and the echoed history. The dock's "shell" (`app/shell`) is Home, Profile and Settings, not a terminal. The PTY in `aura-exec-tools` and `aura-node`'s `terminal_ws` have no desktop input widget. So this is the one surface to fix, in two crates.

## The fix: the App says which face, the desktop takes it from the grid

- In `aura-ui-terminal/src/view/chat/input.rs`, add a public enum `InputFace { Prose (default), Terminal }` and a field `face: InputFace` on `HostedInput`. Doc it this way: terminal input is set in the terminal's own face, as the commands and output around it are. Re-export it next to `HostedInput` in `view/chat/mod.rs`, and update the module doc.
- In `renderer/input/native.rs::hosted`, set `face` to `Terminal` when `app.terminal_pane()` (the TERMINAL tab is showing, inline prompt or box), else `Prose`. This is the chosen default: anything typed while the terminal pane shows is typed into the terminal, including a login or code prompt that takes the line there. Its label cells are monospace already.
- In `aura-desktop/src/chat/look.rs`, add a small `TypedLook { family, metrics, ink }` with `TypedLook::of(face, &Spacing, &ChatColors)`:
  - **Prose** keeps today's values: Sans, `space.prose(f32::INFINITY)`, `colors.text`.
  - **Terminal** uses the grid brush's own values: `Family::Mono`, `space.mono()` (`metrics.font_size`, `cell_h`) and `colors.fg` (`palette.fg`, the brush's default ink).

  Both read from `Metrics` and `Palette`, the same source the brush reads, so they can't drift apart. A `span` helper builds each `RichSpan`: the family plus the span's bold and italic (as the brush's `Look::face` does), coloured with `ChatColors::term(span.style.fg, ink)`. No prose input span sets bold or italic today, so the box looks unchanged.
- In `aura-desktop/src/chat/input.rs`, `paint_row` takes `TypedLook::of(canvas.input.face, ..)` once. It uses it for the row's spans and the placeholder, which stays in `colors.muted` but in the look's family. It passes `look.metrics` into `lay` instead of the hard-coded `space.prose(f32::INFINITY)`. The layout cache key already hashes the metrics and faces, so prose and terminal layouts never mix. Caret, chips, selection, `char_at` and IME still use the `RichLayout`. In Geist Mono each advance is 0.6 em, which equals `metrics.cell.width`, so the caret and clicks land on the App's columns.

## Docs and changelog

- In `docs/desktop-native-chat.md`, replace the "possible follow-up" sentence in decision 26 with a pointer to a new decision 28. Decision 28, "The terminal's prompt in the terminal's face", covers `InputFace`, `TypedLook` and the tests.
- Add `repos/aura-harness/changelog.d/<branch-suffix>.md` (named after the branch `git_start_task` makes), with a `##### Fixed` entry: text typed at the TERMINAL tab's prompt now uses the terminal's font, size and colour.

## Tests

- In `aura-ui-terminal/src/app/host_chat/input_tests.rs`, the CHAT tab's hosted input has `InputFace::Prose`. After `select_pane_tab(PaneTab::Chat(ChatTab::Terminal))` and typing `ls -la`, it has `InputFace::Terminal`, with the typed text in its row.
- In a `#[cfg(test)]` module in `aura-desktop/src/chat/look.rs`, `TypedLook::of(Terminal, ..)` is `Family::Mono` at `metrics.font_size` and `cell.height`, with `palette.fg` as ink. Those are the values `paint_cells` uses. `Prose` is unchanged.
- In `aura-desktop/src/shell/window/ime/tests/states.rs`, using the existing `terminal()` stage, type `ls -la`. The painted row's text is 6 cells wide (`widest_text() - row(0)[0]` within 1 px of `6 * metrics.cell.width`), so it sits on the grid's columns as the output does. The same text in the CHAT tab is not 6 cells wide. The existing terminal IME test there still passes.

## Checks

Run these from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Every touched file stays well under 500 lines. Then ship with `git_ship` and let the merge queue land it.

## What could go wrong

- **Line height:** the mono layout uses the same `cell_h` line height as the brush, so baselines should match the prompt cells. If a snapshot or golden test shifts, look at it before accepting the change.
- **Pixel snapshots:** only a snapshot that shows the TERMINAL tab with typed text changes. `panes` in `shell/snapshot/screens.rs` has an empty prompt, so its pixels should not move.
- **Other members' work:** no files of RUS571 (chat markdown code spans), RUS564 (reply card) or RUS567 (member card) are touched.
