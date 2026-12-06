---
name: Blank line before the turn footer
overview: Give the desktop chat's turn footer (model, tokens, cost, who paid) one full blank line above it, as the terminal already does, by putting a Space element before the Meta element in the shared chat doc and dropping the desktop's half-line nudge. Tests cover text and list endings in both the doc and the desktop paint.
created_at: 2026-12-06T02:23:15Z
author: 876c7b9a24c8380009f0b163d2efc5ebbf371fc2350ed91fc8c96702ffa675c9
model: claude/claude-opus-5-5
machine: aura-rus547-876c
todos:
- id: doc-space
  content: Add push_meta in chat_lines/doc/mod.rs (Space before Meta, no double) and use it in build_block and lone_text
  status: pending
- id: desktop-meta
  content: Drop the half-line offset from Element::Meta in aura-desktop chat/block.rs
  status: pending
- id: docs
  content: Note the Space before Meta in view/chat/mod.rs and docs/desktop-native-chat.md
  status: pending
- id: fix-senders-test
  content: Update senders/tests.rs headed-reply test to expect Space before Meta
  status: pending
- id: doc-tests
  content: 'Add doc/meta_tests.rs: text, list and code endings in doc and terminal rows, plus a no-double-up check'
  status: pending
- id: desktop-tests
  content: Add aura-desktop chat/footer_gap_tests.rs measuring a one-line gap for text and list endings
  status: pending
- id: changelog
  content: Add changelog.d/chat-blank-line-before-turn-footer-rus547.md
  status: pending
- id: checks-ship
  content: Run fmt, clippy, tests for both crates and check_file_size.sh, then git_ship
  status: pending
---

# Blank line before the turn footer

Give the desktop chat's turn footer (model, tokens, cost, who paid) one full blank line above it, as the terminal already does, by putting a Space element before the Meta element in the shared chat doc and dropping the desktop's half-line nudge. Tests cover text and list endings in both the doc and the desktop paint.

## Todos

- [ ] Add push_meta in chat_lines/doc/mod.rs (Space before Meta, no double) and use it in build_block and lone_text
- [ ] Drop the half-line offset from Element::Meta in aura-desktop chat/block.rs
- [ ] Note the Space before Meta in view/chat/mod.rs and docs/desktop-native-chat.md
- [ ] Update senders/tests.rs headed-reply test to expect Space before Meta
- [ ] Add doc/meta_tests.rs: text, list and code endings in doc and terminal rows, plus a no-double-up check
- [ ] Add aura-desktop chat/footer_gap_tests.rs measuring a one-line gap for text and list endings
- [ ] Add changelog.d/chat-blank-line-before-turn-footer-rus547.md
- [ ] Run fmt, clippy, tests for both crates and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The terminal and the desktop app take the footer from different paths.

- **Terminal.** `push_footer` in `crates/ui/aura-ui-terminal/src/renderer/chat_lines/layout.rs` already pushes one blank row before the footer line, unless the block already ends on a blank row. The existing test `tool_rows_that_close_a_turn_sit_a_gap_over_its_footer` checks this for a tool-row ending. The terminal needs no code change.
- **Desktop.** The desktop paints the chat doc built in `crates/ui/aura-ui-terminal/src/renderer/chat_lines/doc/mod.rs`. For a text block (`BlockRole::Agent` or `User`) and for a plan card, `build_block` and `lone_text` append `Element::Meta` straight after the last content element. `crates/surface/aura-desktop/src/chat/block.rs` then paints `Element::Meta` with only `self.y += self.pen.space.line / 2.0` above it. That half line is the gap in the screenshot, where a bullet list runs into the footer.
- **Desktop row blocks** (a turn that ends on tool rows) are `Element::Mono` of the terminal's own rows. Those rows already hold the terminal's blank row and footer, so they already show the full gap.

## The change

The fix gives the doc the same blank line the terminal leaves. `Element::Space` is documented as "a blank line's height between two elements, where the terminal leaves a blank row", and the desktop paints it as exactly one `space.line`.

- In `doc/mod.rs`, add a small private helper, `push_meta(elements: &mut Vec<Element>, meta: Option<String>)`. When there is a meta, it pushes `Element::Space` and then `Element::Meta`. It skips the Space when `elements` is empty or already ends in `Element::Space`, so the gap never doubles. This mirrors `push_footer`'s "already separated" check.
- Use the helper in both places that append meta: the text arm of `build_block`, after the attachments, and the plan-card branch of `lone_text`. With that, a paragraph, list, code block, table, attachments or plan card all get the same single line. Tool-row endings keep the terminal's rows, which already have the gap.
- In `crates/surface/aura-desktop/src/chat/block.rs`, remove `self.y += self.pen.space.line / 2.0;` from the `Element::Meta` arm so the gap is the Space's one line and not 1.5 lines.
- Add one sentence to the `Meta` doc comment in `crates/ui/aura-ui-terminal/src/view/chat/mod.rs`: the doc puts a `Space` before it, as the terminal leaves a blank row. Change the `Meta` bullet in `docs/desktop-native-chat.md` to say the same.

Copying a selection that spans the reply and its footer now gets one empty line between them (`select/text.rs` already maps `Space` to an empty line). That matches the terminal.

These edits touch only the footer's spacing. They leave the chat side padding (RUS543), the running-tool rows (RUS542) and the zui work (RUS531) alone.

## Tests

- Update `a_headed_reply_starts_with_its_sender_and_ends_with_the_turns_meta` in `chat_lines/senders/tests.rs` to expect `Header, Paragraph, Space, Meta`.
- Add `chat_lines/doc/meta_tests.rs`, registered with `#[cfg(test)] mod meta_tests;` in `doc/mod.rs`. `doc/tests.rs` is at 477 lines, so the new tests can't go there. The file has three groups of tests.
  - A table-driven test lays out a chat of a user prompt and a reply that has `set_model("claude-sonnet")`, through a `ChatLineCache` as `doc/tests.rs::laid_out` does. It runs for a text ending (`"All done."`), a list ending (`"Done:\n\n- one\n- two"`) and a code-block ending. It asserts that the reply block's last three outline entries are the content element, `Space` and `meta claude-sonnet…`, and that exactly one `Space` sits before the meta.
  - The same test reads the terminal's rows of that block from `cache.blocks()`. It asserts that the footer row is preceded by exactly one blank row, with non-blank content above that, so both front ends match.
  - A no-double-up test calls `push_meta` on elements that already end in `Space` and checks that only one `Space` precedes `Meta`.
- Add `crates/surface/aura-desktop/src/chat/footer_gap_tests.rs`, registered with `#[cfg(test)]` in `chat/mod.rs`. `chat/tests.rs` is at 499 lines. For the text ending and the list ending, the test builds an `App` with a prompt and a reply that has a model set, then runs `hosted` and `paint` from `super::tests`. It finds the meta element's index in `view.doc.blocks.last()`, and the text spots for the meta and for the last content element in `painter.painted_spots()`. It asserts that the meta's top minus the content's bottom is one line, `Metrics::new(14.0).cell.height`, within 1 px. If a prose layout's height falls short of the line, the test compares the start of each element instead.

## Shipping

Work on the current branch, `aura/chat-blank-line-before-turn-footer-rus547`, which is already named for this task. Add `repos/aura-harness/changelog.d/chat-blank-line-before-turn-footer-rus547.md` with a `##### Fixed` note: in the desktop chat, the turn's footer line now sits one blank line below the reply, whatever it ends with, as in the terminal. Before, it was half a line under the last text or list item.

Run these from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`. Then run `git_ship`.
