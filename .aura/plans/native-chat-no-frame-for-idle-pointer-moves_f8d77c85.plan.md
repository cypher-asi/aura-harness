---
name: 'Native chat: no frame for idle pointer moves'
overview: Pointer moves over the desktop native chat will ask for a frame only when what is lit under the pointer changes (a link, copy button, step toggle or attachment), not when the pointer slides from one character of plain text to the next. Tests cover both cases.
created_at: 2026-12-03T08:10:41Z
author: 11e10ac4e80ad0f05cf660ffa7d2d6bde3cb61ab5bb27fbdc05f25484cf3031e
model: claude/claude-opus-5-5
machine: aura-rus291-11e1
todos:
- id: lights
  content: Add ChatHit::lights in chat/hits.rs with its doc comment
  status: pending
- id: point-chat
  content: Make point_chat mark dirty only when the lit hit changes, including on leaving the chat
  status: pending
- id: tests
  content: Add tests/native_hover.rs (idle text move clean; link/copy/text transitions dirty), make spot pub(super), register module
  status: pending
- id: changelog
  content: Write changelog.d/native-chat-no-redraw-on-idle-pointer-mo-rus291.md
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-desktop tests and the file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Native chat: no frame for idle pointer moves

Pointer moves over the desktop native chat will ask for a frame only when what is lit under the pointer changes (a link, copy button, step toggle or attachment), not when the pointer slides from one character of plain text to the next. Tests cover both cases.

## Todos

- [ ] Add ChatHit::lights in chat/hits.rs with its doc comment
- [ ] Make point_chat mark dirty only when the lit hit changes, including on leaving the chat
- [ ] Add tests/native_hover.rs (idle text move clean; link/copy/text transitions dirty), make spot pub(super), register module
- [ ] Write changelog.d/native-chat-no-redraw-on-idle-pointer-mo-rus291.md
- [ ] Run fmt, clippy -D warnings, aura-desktop tests and the file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why plain text redraws today

`Shell::point_chat` in `repos/aura-harness/crates/surface/aura-desktop/src/shell/pointer/chat.rs` stores the chat hit under the pointer in `pointer.chat_hover` and sets `self.dirty = true` whenever the hit differs from the last one. Over plain text the hit is `ChatHit::Text { block, element, part, byte }` (`chat/hits.rs`). The `byte` is the caret position under the pointer, so it changes with nearly every move across a line. Each change marks the shell dirty, and the window's pacer asks for a frame.

Nothing painted depends on where the pointer sits within text. The only thing a text hit drives is the cursor shape (`chat_cursor` returns `CursorIcon::Text`). The window sets the cursor in `about_to_wait` (`shell/window/mod.rs`) on every loop pass, whether or not a frame is drawn, so a cursor change needs no frame. The grid chat never redrew here because its terminal hover only changed on clickable items.

## The change

Add a small predicate to `ChatHit` in `chat/hits.rs`, `pub const fn lights(self) -> bool`. It is true for `Link`, `Copy`, `Toggle` and `Attachment`, and false for `Text`. Its doc comment says why: those can be drawn differently while hovered (RUS288's copy buttons light on hover), while text looks the same wherever the pointer is on it and only the cursor changes, which the window sets without a frame.

In `point_chat`, keep storing every hit in `pointer.chat_hover` as now, so `chat_cursor` and `cursor_icon` behave exactly as they do today. Only the dirty rule changes. A private helper `lit(hit: Option<ChatHit>) -> Option<ChatHit>` returns `hit.filter(|hit| hit.lights())`, and:

```rust
let hit = self.chat_hit(in_grid);
let was = std::mem::replace(&mut self.pointer.chat_hover, hit);
self.dirty |= lit(was) != lit(hit);
```

When the pointer leaves the chat, the early branch becomes `self.dirty |= lit(self.pointer.chat_hover.take()).is_some();`. Leaving plain text then asks for no frame. Leaving a link or button still does.

Moves that change something visible still ask for a frame. These are text to link, link to text, link to another link, and onto or off a copy button, toggle or attachment. Chrome hovers, the GRAPH canvas hover and the terminal UI's own hover keep their existing dirty checks in `point_grid` and are not touched.

## Tests

Add a new test module `repos/aura-harness/crates/surface/aura-desktop/src/shell/pointer/tests/native_hover.rs` and register it as `mod native_hover;` in `tests/mod.rs`. A new file avoids conflicts with RUS283's edits to `native_chat.rs` and with others working in the chat. It reuses the `native()` fixture from `native_chat.rs`. That file's `spot` helper becomes `pub(super)`, a one-line change far from RUS283's edits.

- The first test, `plain_text_under_a_moving_pointer_asks_for_no_frame`, moves the pointer onto a text hit and draws, then checks that `stage.shell.dirty()` is false as a precondition. It then uses `painter.chat().find` to locate a point in the same block, element and part with a different `byte`. It moves there and asserts the cursor is still `CursorIcon::Text` and that `dirty()` stays false.
- The second test, `a_link_or_copy_button_under_the_pointer_asks_for_a_frame`, starts from clean text. Moving onto the link makes `dirty()` true and the cursor `Pointer`. After a draw, the same move again stays clean. Moving back to text is dirty again because the link's hover ended. After a draw, moving onto the copy button is dirty with a `Pointer` cursor.

If the native fixture is still dirty after its draws, for example because a notice is animating, the test draws again or moves the clock forward until it is clean before checking. It must not weaken the assertion.

The existing tests `a_link_is_a_hand_and_the_words_round_it_are_text` and `a_url_in_a_warning_is_a_link_alone_or_after_another_notice` must keep passing unchanged, together with the rest of the `aura-desktop` pointer tests.

## Branch and shipping

The bug is on main, and RUS283's branch does not touch `pointer/chat.rs` or `chat/hits.rs`. Work therefore starts from main on the current fresh branch `aura/native-chat-no-redraw-on-idle-pointer-mo-rus291`, not on RUS283's unlanded branch, so this fix does not carry their commits into the queue. `git_ship` merges main in before pushing. If RUS283 lands first, the only overlap is the two `set_host_chat(true)` lines they remove from `native_chat.rs`, which the new file does not use.

Add a changelog fragment at `repos/aura-harness/changelog.d/native-chat-no-redraw-on-idle-pointer-mo-rus291.md` in the house style: a `###` title and a `##### Fixed` entry saying that moving the pointer over plain text in the desktop chat no longer redraws the window.

## Checks

Run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-desktop pointer::tests::` and then the full `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

No dependencies change, so hakari is not needed.
