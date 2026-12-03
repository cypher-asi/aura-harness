---
name: 'Inbox list: remove the thread chevron'
overview: Drop the ▸/▾ chevron from INBOX thread rows, which a click never folds, and close up the gap so the dot, subject, count and time stay aligned. Message rows of an unfolded thread move in by the same two columns so they still sit under the subject.
created_at: 2026-12-02T07:05:29Z
author: b5de162204b03fe83c5da295ddd68ee370a2ec5ef7da6b19b607f5dfd96005e4
model: claude/claude-opus-5-5
machine: aura-rus228-b5de
todos:
- id: mail-row
  content: Drop the arrow from thread_line, set THREAD_PREFIX to 3 and MESSAGE_INDENT to 3 spaces, remove MailRow::Thread.expanded
  status: pending
- id: renderer
  content: Stop passing expanded in renderer/inbox mail_row; update doc comments in both files
  status: pending
- id: tests
  content: Update the two inbox renderer tests and add thread_rows_line_up_without_a_chevron
  status: pending
- id: checks
  content: cargo fmt, test and clippy for aura-ui-terminal, desktop panel_rest test, file-size check
  status: pending
- id: changelog
  content: Add changelog.d entry under repos/aura-harness
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Inbox list: remove the thread chevron

Drop the ▸/▾ chevron from INBOX thread rows, which a click never folds, and close up the gap so the dot, subject, count and time stay aligned. Message rows of an unfolded thread move in by the same two columns so they still sit under the subject.

## Todos

- [ ] Drop the arrow from thread_line, set THREAD_PREFIX to 3 and MESSAGE_INDENT to 3 spaces, remove MailRow::Thread.expanded
- [ ] Stop passing expanded in renderer/inbox mail_row; update doc comments in both files
- [ ] Update the two inbox renderer tests and add thread_rows_line_up_without_a_chevron
- [ ] cargo fmt, test and clippy for aura-ui-terminal, desktop panel_rest test, file-size check
- [ ] Add changelog.d entry under repos/aura-harness
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where the list is drawn and what a row does

The INBOX list is the Kernel panel's INBOX tab in `aura-ui-terminal`. `renderer/inbox/mod.rs` turns each `InboxRow` into a `MailRow`, and `view/mail.rs` draws it. A thread row is ` ● ▸ subject (n) … participants  HH:MM`. The desktop has no inbox code of its own: it paints the same `MailRow` lines (`ListRow::Mail` in `view.rs`), so one change covers both.

What the rows actually do, from `app/inbox/mod.rs` and `app/members/mod.rs`:

- A left click on any row (thread or message) does not fold anything. It highlights the row and opens the thread in the detail view over the chat (`click_inbox_row`, then `open_thread`).
- A thread folds or unfolds only from its right-click menu (`thread_menu_at`, `MenuItem::Fold`). Nothing reacts to a click on the chevron itself.

So no row has a chevron you can click to expand, and the user is right that it suggests an action that isn't there. **Decision: drop the chevron from every thread row.** Folding stays in the right-click menu, and an unfolded thread still shows as its indented messages under it. The thread view's message headers (`message_header` in `renderer/inbox/mod.rs`) keep their ▸/▾, because clicking those does fold a message (`click_thread`). No other chevron list is touched.

## The change in `view/mail.rs`

- `thread_line` stops drawing the arrow. The row becomes ` ● subject (n) … participants  HH:MM`. `THREAD_PREFIX` goes from 5 to 3 (` ● `) so the width maths for subject room, padding and the right-hand end stays exact and the time column stays flush right. A read thread draws a space in the dot column, so subjects line up whether or not a row is unread.
- `MESSAGE_INDENT` goes from five spaces to three. The `↩` marker then still sits under the subject's first column and the names two columns in, as before. Without this, messages would be pushed two columns further right than the subject they belong to.
- The `expanded` field leaves `MailRow::Thread` and the private `Thread` struct because nothing draws it now. `InboxRow::Thread::expanded` stays, since the app's fold state and its tests use it. `renderer/inbox/mod.rs` `mail_row` stops passing it on.
- Update the doc comments and examples in both files (`● ▾ Review parser changes`, `● ▾ subject (3)`, "Columns before a thread's subject") to the new layout.

## Tests in `renderer/inbox/tests.rs`

- `thread_rows_show_their_dot_arrow_subject_count_and_participants` becomes `thread_rows_show_their_dot_subject_count_and_participants`. It expects `● Tokenizer review (2)` and asserts that neither thread row contains `▸` or `▾`.
- `unfolding_a_thread_lists_its_messages_under_it` expects `● Tokenizer review (2)` with no `▾` after the menu unfolds it. Instead of the old hard-coded seven-space indent, it checks that the `↩` of the reply is in the subject's column and the names are two columns in.
- New test `thread_rows_line_up_without_a_chevron`: click the first thread so it becomes read (its dot is now a space), render again, and assert that both rows start their subject in the same column, end their time in the same column, and contain no `▸`/`▾`. A small helper returns the char column of a substring in a row, as the existing `press` helper already does.

The desktop's `panel_rest.rs` inbox test compares the view path against the grid path, so it doesn't depend on the glyph. It should still pass unchanged.

## Checks and shipping

- Run `cargo fmt`, `cargo test -p aura-ui-terminal` and `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` from `repos/aura-harness`, plus `cargo test -p aura-desktop panel_rest` for the desktop inbox paint test, and `bash repos/aura-harness/scripts/check_file_size.sh`.
- Add `repos/aura-harness/changelog.d/inbox-list-remove-chevron-on-unclickable-rus228.md` with a "Changed" entry: INBOX thread rows no longer show a fold chevron, since a click opens the thread rather than folding it; folding stays in the row's menu.
- The current branch `aura/inbox-list-remove-chevron-on-unclickable-rus228` is already fresh off main, so ship from it with `git_ship`. These files don't overlap with RUS224's sidebar projects list or RUS226's chat input, so no coordination is needed. Don't wait for PR checks, because Actions is billing-locked.
