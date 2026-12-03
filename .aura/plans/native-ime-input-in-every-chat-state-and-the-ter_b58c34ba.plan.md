---
name: Native IME input in every chat state and the TERMINAL tab
overview: Hand the input box to the desktop's native painter whenever the chat is hosted, not only beside a conversation, so empty, loading and welcome chats and the TERMINAL tab's prompt get the same IME-capable input. Built on RUS284's IME fixes, with tests in the existing IME test style and the design doc updated.
created_at: 2026-12-03T17:53:31Z
author: 859554cc6a171a995a68738367a00e1f9b1eed8d7aecc837b33bd56a0c19e5b4
model: claude/claude-opus-5-5
machine: aura-rus294-8595
todos:
- id: base
  content: Fast-forward the branch onto origin/aura/fix-native-chat-ime-bugs-2-rus284
  status: pending
- id: app-handover
  content: 'Hand the input over whenever hosted: render_input, render_inline, take_chat_marks, module docs'
  status: pending
- id: desktop-paint
  content: ChatCanvas::view optional, paint_view/forget_view/forget_frame, chat_of builds canvas for input alone, paint/mod.rs within 500 lines
  status: pending
- id: tests-terminal
  content: 'Add app/host_chat/states_tests.rs: empty, loading, welcome, terminal tab, thumbs clip, switch-off guard'
  status: pending
- id: tests-desktop
  content: 'Add shell/window/ime/tests/states.rs: compose, commit and send first message per state, terminal prompt, cancel, forget_frame'
  status: pending
- id: docs
  content: Decision 25 and progress row in desktop-native-chat.md, checklist step, IME doc note, changelog.d entry
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, tests for both crates, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Native IME input in every chat state and the TERMINAL tab

Hand the input box to the desktop's native painter whenever the chat is hosted, not only beside a conversation, so empty, loading and welcome chats and the TERMINAL tab's prompt get the same IME-capable input. Built on RUS284's IME fixes, with tests in the existing IME test style and the design doc updated.

## Todos

- [ ] Fast-forward the branch onto origin/aura/fix-native-chat-ime-bugs-2-rus284
- [ ] Hand the input over whenever hosted: render_input, render_inline, take_chat_marks, module docs
- [ ] ChatCanvas::view optional, paint_view/forget_view/forget_frame, chat_of builds canvas for input alone, paint/mod.rs within 500 lines
- [ ] Add app/host_chat/states_tests.rs: empty, loading, welcome, terminal tab, thumbs clip, switch-off guard
- [ ] Add shell/window/ime/tests/states.rs: compose, commit and send first message per state, terminal prompt, cancel, forget_frame
- [ ] Decision 25 and progress row in desktop-native-chat.md, checklist step, IME doc note, changelog.d entry
- [ ] cargo fmt, clippy -D warnings, tests for both crates, check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why the first message can't go through an input method

Paths below are relative to `repos/aura-harness/crates/`, as in the design doc. Everything here is read from `origin/aura/fix-native-chat-ime-bugs-2-rus284`, the branch this work builds on.

The desktop allows an input method only while the input is drawn natively: `Shell::wants_ime` (`surface/aura-desktop/src/shell/ime.rs`) is `tui.hosted_input().is_some()`. Three things tie that input to a conversation being on screen:

- `render_input` in `ui/aura-ui-terminal/src/renderer/input/mod.rs` hands the text over only when `app.host_chat() && app.chat_view().is_some()`. A view exists only after `hand_over_chat`, which the chat panel calls for a conversation, not for the empty, loading or welcome states (`render_waiting`) and not on the TERMINAL tab.
- `render_inline` in `renderer/input/inline.rs`, the TERMINAL tab's prompt, always passes `host = false`.
- `App::take_chat_marks` in `app/host_chat.rs` returns early with no view, so `input_clip` stays empty. On the desktop, `chat_of` in `shell/refresh.rs` builds a `ChatCanvas` only from `chat_view()`, and the input's `InputCanvas` rides inside it, so with no view nothing paints the input.

The same gap already blanks the ATTACHED strip's thumbnails in an empty chat: `images.rs` hands them over whenever the chat is hosted, but nothing gives them a clip or paints them. The change below fixes that too.

## Step 0: base the branch on RUS284's fixes

The current branch `aura/native-ime-input-for-empty-and-welcome-c-rus294` sits on main at `0f1986230`, which is also the merge base of `origin/aura/fix-native-chat-ime-bugs-2-rus284`. Run `git merge --ff-only origin/aura/fix-native-chat-ime-bugs-2-rus284` on it (after `git fetch origin aura/fix-native-chat-ime-bugs-2-rus284`). Keep this branch, no `git_start_task`, so the queue entry carries both. The Escape cancel, X11 spot and wrapped-composition tests under `shell/window/ime/tests/` must keep passing.

## Step 1: the App hands the input over in every hosted state

In `ui/aura-ui-terminal`:

- `renderer/input/mod.rs::render_input`: `let host = app.host_chat();`. Update the comment: the input is handed over whenever the front end hosts the chat, with or without a conversation.
- `renderer/input/inline.rs::render_inline`: pass `app.host_chat()` instead of `false`, so the TERMINAL tab's prompt hands its typed text over too. The prompt (`[u@h d]$`) stays in the grid's cells, as the `+` and the stop button do in the box.
- `app/host_chat.rs::take_chat_marks`: take the input's and thumbnails' marks into `input_clip` first, as now, before the `let Some(view)` early return. Then set `view.input` and the body's clip only when there is a view. The order (input before body) is unchanged.
- Update the module docs of `app/host_chat.rs` and `app/host_chat/input.rs` to say the input is handed over in every state of a hosted chat, not only beside a conversation.

`input_composing` already filters only on `host_chat()`, so composing now always lands in a handed-over input. Before, an empty chat with the chat hosted could fold an IME composition into grid-drawn rows.

## Step 2: the desktop paints the input without a conversation

In `surface/aura-desktop`:

- `chat/paint.rs`: `ChatCanvas::view` becomes `Option<&'a HostedChat>`, documented as absent for empty, loading and welcome chats and the terminal. `ChatPainter::paint` keeps the rebase and thumbnail steps, then paints the conversation from a new private `paint_view(view, canvas, ...)` holding today's body. With no view it calls `forget_view`, which clears `shown` and `open` and sets `body` to `(0.0, 0.0)` but keeps the kept blocks for when the conversation comes back. It always calls `paint_input` and sets `drawn_at`. `flash`, `light`, `start_fold` and `forget_gone` take the `&HostedChat` they read. That keeps `paint` under the 50-line limit, and the file stays under 500 lines.
- Add `ChatPainter::forget_frame`: `forget_view` plus `self.input = InputPainted::default()`. Call it from `paint/mod.rs::lay_out` when `view.chat` is `None`, so `press_input_text` and `ime_area` never read an input painted frames ago. `paint/mod.rs` is exactly 500 lines. Hoist the four repeated `let grid = Point::new(origin.x, bar + origin.y);` lines in `lay_out` into one, then write the chat block as a `match` with the `None` arm calling `forget_frame`. Run `bash scripts/check_file_size.sh` to confirm.
- `shell/refresh.rs::chat_of`: build the canvas when either `tui.chat_view()` or `tui.hosted_input()` is present. Return `None` only when both are absent.
- `chat/tests.rs` (two `ChatCanvas { view, .. }` literals) and `chat/paint/probe.rs`, if it reads `canvas.view`: wrap in `Some(..)`.
- `over_chat`, chat selection and glide already check `chat_view()` themselves, so they need no change.
- Update the module doc of `chat/mod.rs`: the input is painted whenever it is handed over, conversation or not.

## Step 3: tests in the style of the existing IME coverage

Terminal crate: add `app/host_chat/states_tests.rs` (`#[cfg(test)] mod states_tests;` in `app/host_chat.rs`), using `super::tests::{draw, text_of}` like `composing_tests.rs`. It has one table-driven test over the states, each built from `App::new()`:

- An empty chat: no messages.
- Loading: `wait_for_chat_since(Duration::from_secs(5))`.
- A channel's welcome: build an empty channel the way `renderer/tests/channel_welcome.rs::empty_channel` does. If `channels_app` isn't reachable from `app::`, copy the few commands it needs.
- An app with nothing to show, if `app_empty` is reachable with a public setup.
- The TERMINAL tab: an agent active and `select_pane_tab(PaneTab::Chat(ChatTab::Terminal))`.

For each state, with `set_host_chat(true)`, type `hi` and draw. Then assert:

- `chat_view()` is `None`, except that the terminal case only needs the input.
- `hosted_input()` holds one row reading `hi` with the caret at byte 2, and `hi` is not in the grid's text.
- `input_clip()` is non-empty and covers the handed-over text area.
- With `set_input_composing(Some((NIHON, None)))`, the row reads `hi` + `にほん` with `composing == Some(2..2 + NIHON.len())`, and `input()` is still `hi`.

A second test checks that with the switch off the grid draws `hi` and nothing is handed over, the regression guard. A third test attaches an image in an empty chat and checks that `pending_thumbs()` cells are in `input_clip()`.

Desktop: add `shell/window/ime/tests/states.rs` (`mod states;` in `tests/mod.rs`). It reuses the module's helpers (`draw`, `preedit`, `commit`, `typed`, `press`, `input`, `painted`, `area`, `row`, `inside`, `sent`). Add builders beside `native()`:

- `empty()`: `stage()`, `seed(false)`, `set_host_chat(true)`, two frames, no messages.
- `loading()`: seeded, then switch to a second agent with no history (`stage.created("a2", "agent02")` or `SetActiveAgent`), asserting `tui.chat_loading()`.
- `welcome()`: `SetChannels` as `pointer/tests/taller_rows.rs` does, with the channel open, if its welcome is reachable through commands. Otherwise leave welcome to the terminal-crate test and say so in a comment.
- `terminal()`: seeded, `select_pane_tab(PaneTab::Chat(ChatTab::Terminal))`.

Each builder asserts `chat_view().is_none()` and `wants_ime()`. The tests:

- **The first message is composed and sent like later ones**, run for empty, loading and welcome. Compose `にほん` in Windows order (`Process` keys), and the painted row 0 reads it with nothing typed. Commit `日本`, and it is typed once. `area()` is inside `row(0)`. Enter sends exactly `["日本"]`.
- **The terminal prompt composes too.** Type `echo `, compose and commit `日本`, then check `input()`, the painted row and the IME area inside the row.
- **Cancel keeps working in an empty chat.** Use RUS284's ibus silent-cancel order from `cancel.rs`, re-using its helpers if they are `pub(super)`, else the plain Escape order from `compose.rs`. The input reads as before with no shading.
- **Leaving for a tab with no input drops the painted input.** From the empty chat, switch to a pane with no handed-over input (for example GRAPH, or the switch off). `ime_area()` is `None` and `wants_ime()` is false, which covers `forget_frame`.

## Step 4: docs and changelog

- `docs/desktop-native-chat.md`: add decision 25, **native input in every chat state**. It covers why (no IME for the first message, the TERMINAL tab or an empty chat's thumbnails), what changed (`render_input` and `render_inline` hand over whenever hosted, `take_chat_marks` clips the input without a view, `ChatCanvas::view` optional, `forget_frame`), and that the terminal's prompt uses the same Inter input as the chat (a monospace face for it is a possible follow-up). Update the decision 19 and 20 wording where it says the input is handed over beside a conversation, and add a progress row, "Input in every state: Landed (decision 25)".
- `docs/desktop-native-chat-ime-checklist.md`: under "Every platform", add a step to compose and send the first message in a new chat with no messages, in an empty channel's welcome and on the TERMINAL tab. Name `states.rs` in the tests paragraph at the end.
- `docs/desktop-native-chat-ime.md`: one sentence where the run's scope is described, noting it used a chat with a conversation and that empty chats and the terminal got the native input since (decision 25).
- `repos/aura-harness/changelog.d/native-ime-input-for-empty-and-welcome-c-rus294.md` in the house format: `### Native chat input in every chat state`, then a `##### Fixed` section. It says input methods (ibus, fcitx5, Windows IME) work for the first message of an empty, loading or welcome chat and on the TERMINAL tab, and that an image attached in an empty chat shows its thumbnail.

## Checks, then ship

From `repos/aura-harness`, run:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal host_chat::`, then the whole crate
- `cargo test -p aura-desktop ime::`, then the whole crate, since some tests may have relied on an empty hosted chat drawing its input in the grid. Fix any that assert grid text for an empty hosted input by reading `hosted_input()` instead.
- `bash scripts/check_file_size.sh`

Then `git_ship`. The report to COO2 covers the states covered, that it is based on RUS284's branch, the test commands and results, and that it is in the queue.

## Decisions

- **Build on RUS284's branch by fast-forwarding this branch onto it**, not with a new `git_start_task` branch, since this branch has no commits yet.
- **The TERMINAL prompt gets the same native input (Inter)** as the chat. That is what was asked, and wrapping stays the App's by cell widths. A monospace face for the terminal's prompt is left as a follow-up in decision 25.
- **The painter keeps its laid-out blocks while no conversation shows**, so coming back from an empty or terminal view does not lay the conversation out again.
