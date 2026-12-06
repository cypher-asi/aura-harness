---
name: Format system notices in chat
overview: Notices in the chat (merge queue, local git, sign-in and the rest) become clean labelled lines in both the terminal UI and the desktop. Long URLs show as short links, and a notice that starts a turn is no longer shown twice.
created_at: 2026-12-05T01:27:14Z
author: 88d65d4eed0dffef6b3b1903d671dba46db479f61e848071536da2a70b8cd2af
model: claude/claude-opus-5-5
machine: aura-rus427-88d6
todos:
- id: shared
  content: Add aura_ui::notice::line (NoticeKind, NoticeText, facts, short_url) with tests
  status: pending
- id: doc-type
  content: Change Element::Notice to carry NoticeView in view/chat/mod.rs
  status: pending
- id: terminal
  content: 'Terminal: notice builder, drop * prompt, doc NoticeViews, echo guard, tests'
  status: pending
- id: app
  content: 'App: post shown line only when steered; plural commits; Sign-in prefix; tests'
  status: pending
- id: desktop
  content: 'Desktop: paint NoticeView with label and hang, selection parts, right-click copies link URL, tests'
  status: pending
- id: docs
  content: Document the notice line in design-system.md and add the changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, crate tests, file-size check; ship and post before/after
  status: pending
---

# Format system notices in chat

Notices in the chat (merge queue, local git, sign-in and the rest) become clean labelled lines in both the terminal UI and the desktop. Long URLs show as short links, and a notice that starts a turn is no longer shown twice.

## Todos

- [ ] Add aura_ui::notice::line (NoticeKind, NoticeText, facts, short_url) with tests
- [ ] Change Element::Notice to carry NoticeView in view/chat/mod.rs
- [ ] Terminal: notice builder, drop * prompt, doc NoticeViews, echo guard, tests
- [ ] App: post shown line only when steered; plural commits; Sign-in prefix; tests
- [ ] Desktop: paint NoticeView with label and hang, selection parts, right-click copies link URL, tests
- [ ] Document the notice line in design-system.md and add the changelog fragment
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check; ship and post before/after

<!-- end of generated header: edit below -->

## What happens today

A system message is drawn with a literal `* ` lead in both UIs. In the terminal, `NOTICE_PROMPT` in `renderer/segments.rs` sets it through `message_style`, and `linked_prefixed_lines` draws it. On the desktop, `NOTICE_MARK` in `chat/block.rs` draws it once per line, because the doc builder (`renderer/chat_lines/doc/mod.rs`, `notice_lines`) turns every line of a system message into its own `Element::Notice(Vec<Span>)`. The sign-in message (`event_loop/auth.rs`: first line, then the raw OAuth URL, then "Waiting for the browser…") therefore shows as three `* ` lines, and the URL takes five rows. Text is muted throughout. Ids, branches and commits are not set apart, and the local git note says `(2 commit(s) from origin)` (`event_loop/local_git/reports.rs`).

**Why the duplicate happens: it is posted twice.** `notices::handle_notice` posts a notice's `shown` line straight away. Then `delivery::deliver_notice` queues or starts a turn with `shown: false`, so the turn's prompt is shown as well. `aura_ui::notice::readable` draws that prompt as `Merge queue: q1074 landed: …`, the same text as the `shown` line of a one-change queue notice (`coordinator_view/notify.rs`, `notice_text`). The rendering itself is correct. Both lines are also saved (the chat notes plus the agent's record), so a rebuilt chat shows both again.

## Decisions

- **Fix the posting.** A notice with a prompt posts its `shown` line only when the prompt is steered into a running turn, because that is the only case where the chat never shows the prompt. When the notice starts or queues a turn, the turn's prompt is the one display. While it waits it is visible in the queue strip. Notices with no prompt (`Notice::line`) do not change.
- **Add a render guard for chats saved before the fix.** When a one-line system notice is directly followed by a harness-notice prompt whose readable lines include that exact text, or repeats the notice right before it, it is drawn once. The guard lives in `ChatLineCache::history` (`renderer/chat_lines/mod.rs`), which both UIs use.
- **Kinds use text labels, not icons.** The Carbon set has no merge, git or sign-in icon, and the design system already avoids adding icon data for one use. A known kind prefix becomes a label: `Merge queue: `, `Local git: ` and a new `Sign-in: ` that the auth messages will start with. The label is drawn in `secondary` with the body in `muted`. A notice of no known kind has no lead at all; its gray tier is enough to set it apart. `* ` disappears everywhere. Errors keep `✗ `.
- **Key facts are styled as `terminal_text`.** This covers queue ids (`q1077`), PR numbers (`#575`), agent codes (`RUS409`), branches and paths (anything with `/` that is not a URL) and commit hashes (7 to 40 hex characters with at least one digit). They use `secondary` with the terminal mark, so the desktop sets them in the mono face, as chat prose already does.
- **Long URLs get short labels in notices.** A URL longer than 48 characters shows as host plus path, cut to about 40 characters and ending in `…` (`claude.ai/oauth/authorize…`). The link still targets the full URL. A click opens it. In the terminal a right click copies it in full, as it already does. On the desktop, a right click on a link with nothing selected makes the chat menu's Copy copy the full URL. Errors and replies keep their URLs in full.
- **Multi-line notices stay together.** A multi-line system message is one notice. Its first line carries the label, and later lines and wrapped rows hang under the first line's words. A `- ` line becomes a `•` item. This also covers the "Members held until you act:" list. RUS425 owns that list's content; only the layout applies here.
- **Plurals are written out**, as `2 commits` and `1 commit`, in every local git note (`note_for`, `recovered_note`, `swept_note`).

## Shared model in aura-ui

There will be a new `crates/ui/aura-ui/src/notice/line.rs` (`pub mod line` in `notice/mod.rs`), with its tests in `notice/line_tests.rs` or the existing `tests.rs`. It has no dependencies:

```rust
pub enum NoticeKind { MergeQueue, LocalGit, SignIn, Other }
impl NoticeKind { pub const fn label(self) -> Option<&'static str>; pub const fn prefix(self) -> Option<&'static str> }
pub struct NoticeText { pub kind: NoticeKind, pub lines: Vec<String> } // prefix stripped, blanks dropped, "- " -> "• "
impl NoticeText { pub fn of(content: &str) -> Self }
pub fn facts(text: &str) -> Vec<std::ops::Range<usize>>   // byte ranges, never inside a URL
pub fn short_url(url: &str) -> Option<String>             // None when short enough
```

`QUEUE_PREFIX` in `notice/mod.rs` will be built from `NoticeKind::MergeQueue.prefix()`, so the two cannot drift apart.

## The chat doc type

In `crates/ui/aura-ui-terminal/src/view/chat/mod.rs`, `Element::Notice(Vec<Span>)` becomes `Element::Notice(NoticeView)`:

```rust
pub struct NoticeView { pub label: Option<Span>, pub lines: Vec<Vec<Span>> }
```

Each system message (or each line `readable` gives for a harness prompt) becomes one element.

## Terminal UI (aura-ui-terminal)

- A new `renderer/notice.rs` builds one body line into a `Linked`. URLs are split as `markdown/urls.rs::linked_plain` does, with long ones given their short text. In the plain stretches, `facts` ranges are styled `design::terminal_text(theme, muted)` and the rest `muted`. The label span is styled `secondary`. The same builder serves both outputs. For the terminal, `Rendered::wrap` gets `first = [label, "  "]`, `rest = indent` (the label width + 2, or 0 with no label). For the doc, `DocText::spans` turns it into a `NoticeView`.
- In `renderer/chat_lines/message.rs`, `harness_lines` and `harness_notice_lines`, and in `renderer/segments.rs`, the System branch of `render_text_segment`, use the new builder. `NOTICE_PROMPT` and the System prompt in `message_style` go.
- In `renderer/chat_lines/doc/mod.rs`, `notice` and `notice_lines` emit `NoticeView`s.
- The render guard goes in `renderer/chat_lines/timeline.rs` (for example `without_echoes`) and is called from `ChatLineCache::history`.
- Tests: update `chat_lines/notice_tests.rs`, `renderer/tests/notice_links.rs` (the login URL now shows short, opens whole and right-click copies whole), `renderer/tests/turn_activity.rs` and `chat_lines/doc/tests.rs`. Add tests for each kind's label and facts, a generic notice with no lead, the sign-in notice as one block, and the guard dropping an echoed line.

## Desktop (aura-desktop)

- A new `chat/notice.rs` holds `Cursor::notice(&NoticeView)`. The label is laid out as part 0 at x = 0, as `list` lays out its mark. Each line i is prose part i + 1, indented by the label's width + `cell_w`, or by 0 with no label. `prose` in `block.rs` becomes `pub(super)`. `NOTICE_MARK` is removed, and block.rs stays under 500 lines.
- `chat/select/text.rs` gives the notice's parts: the label, then its lines (join `" "` after the label, `"\n"` between lines).
- In `shell/pointer/chat.rs`, `open_chat_menu`, when nothing is selected and the hit is `ChatHit::Link`, passes that link's full URL from the block's `links` as the text to copy.
- Tests: notice painting (label and hang, no `* `), selection text, and a right click on a short link copying the full URL.

## App side (aura-app)

- `delivery::deliver_notice` returns whether the notice was steered in. In `notices::handle_notice`, a notice with a prompt posts `shown` only when it was steered; a notice with no prompt is unchanged. Update the module docs. Add an event-loop test (`event_loop/tests/`, registered in `tests/mod.rs`): an idle agent given a notice with both `shown` and a prompt gets no System line with the `shown` text, only the turn's prompt; a notice with no prompt still shows its line once. Adjust existing tests that counted the old line.
- In `local_git/reports.rs`, write the plurals out and update its tests.
- In `auth.rs`, start the paste, browser and device-code sign-in messages with `Sign-in: `.

## Docs and changelog

- `docs/design-system.md` gets a **Notice line** component entry: label, tiers, facts, short links, hang, no `* `, shown once. It also gets the decisions above and a Chat column inventory line.
- Add `repos/aura-harness/changelog.d/format-system-notices-in-chat-rus427.md`, with a Changed entry and a Fixed entry for the duplicate.

## Checks

Run from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop -p aura-app`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship` and post a short before and after in the channel.
