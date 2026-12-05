---
name: Agent link hover everywhere
overview: 'Give agent links a visible hover in the desktop app: the native chat underlines the link under the pointer, the pointer turns to a hand over every grid link (QUEUE rows, the merge detail, HOST), and the terminal UI''s agent and plain link styles come from one helper in the design module.'
created_at: 2026-12-04T15:24:42Z
author: 51ccc479a06ffd339b0a0767f7886c5e6517ba000438ac87cee68d80a9648ae0
model: claude/claude-opus-5-5
machine: aura-rus350-51cc
todos:
- id: branch
  content: git_start_task for agent link hover
  status: pending
- id: rich-runs
  content: Add RichLayout::link_runs with tests in text/rich
  status: pending
- id: thickness
  content: Share underline thickness via theme::underline_thickness
  status: pending
- id: chat-hover
  content: Add chat/hover.rs and draw hovered link underline in ChatPainter
  status: pending
- id: wire-hover
  content: Pass pointer chat link hover through ChatInputs to ChatCanvas
  status: pending
- id: chat-tests
  content: Painter and native_hover tests for link and agent-code underline
  status: pending
- id: cursor
  content: Extend hovers_link to QUEUE and HOST links, with tests
  status: pending
- id: design-style
  content: Add design::link_style/agent_link_style and use in info and queue rows
  status: pending
- id: docs
  content: Update STYLEGUIDE and add changelog.d entry
  status: pending
- id: verify-ship
  content: fmt, clippy, tests, check_file_size, then git_ship
  status: pending
---

# Agent link hover everywhere

Give agent links a visible hover in the desktop app: the native chat underlines the link under the pointer, the pointer turns to a hand over every grid link (QUEUE rows, the merge detail, HOST), and the terminal UI's agent and plain link styles come from one helper in the design module.

## Todos

- [ ] git_start_task for agent link hover
- [ ] Add RichLayout::link_runs with tests in text/rich
- [ ] Share underline thickness via theme::underline_thickness
- [ ] Add chat/hover.rs and draw hovered link underline in ChatPainter
- [ ] Pass pointer chat link hover through ChatInputs to ChatCanvas
- [ ] Painter and native_hover tests for link and agent-code underline
- [ ] Extend hovers_link to QUEUE and HOST links, with tests
- [ ] Add design::link_style/agent_link_style and use in info and queue rows
- [ ] Update STYLEGUIDE and add changelog.d entry
- [ ] fmt, clippy, tests, check_file_size, then git_ship

<!-- end of generated header: edit below -->

## How it works today

Agent links are `aura-agent:<id>` links. The terminal UI (`crates/ui/aura-ui-terminal`) draws them in four places, and its cells already react to the pointer:

- Agent codes in the chat's prose (`renderer/chat_lines/doc/codes.rs`).
- The agent code at the right end of a QUEUE entry's first row (`renderer/channel_queue/rows.rs`, `code()`).
- The Agent fact in a merge's detail (`renderer/channel_queue/detail.rs`, through `Info::agent_link_fact`).
- The merge entry panel shown over the chat.

Each of these builds its own hovered style. The terminal chat underlines the code, while QUEUE and the Info document switch to the accent and underline it.

The desktop (`crates/surface/aura-desktop`) is where hover is actually missing, in two ways:

1. **The chat shows nothing on hover.** The desktop paints the chat itself (`chat/paint.rs`), and the terminal UI's cells there are blank. `shell/pointer/chat.rs` records the hovered `ChatHit` in `pointer.chat_hover` and asks for a frame when a link lights, but nothing passes that hover to `ChatPainter`. Links and agent codes in the chat therefore look identical with or without the pointer; only the cursor changes.
2. **Grid links get no hand cursor.** `Shell::cursor_icon` (`shell/pointer/cursor.rs`) shows `CursorIcon::Pointer` only when `App::hovers_link()` is true, and that matches only `HoverTarget::Link | MergeEntryLink`. The QUEUE row's agent code (`HoverTarget::ChannelQueueLink`) and HOST preview links (`HostLink`) get the underline but keep the arrow.

MEMBERS rows, TASKS rows and to-do drawer rows open an agent as a whole row. They are not agent links and already take `surface_hover` on hover, so they stay as they are. The to-do drawer and queue panel are being changed by other members, so I won't edit them.

## Desktop chat: underline the hovered link

When the pointer is on a link in the native chat, every line of that link gets an underline in the link's own color: the accent for an agent code, muted for a web link. This matches the terminal chat's rule ("the pointer over a link underlines every row of it"). It is done once in the painter, so any block that holds a link gets it, with no per-place code.

- In `text/rich/hits.rs`, add `RichLayout::link_runs(link) -> Vec<LinkRun>` (`LinkRun { line, left, right, color }`). It walks the laid spans with `link == Some(link)` and uses `caret` for each line the bytes cover, the same way `select/light.rs` shades a selection. A link that wraps gives one run per line.
- Add `chat/hover.rs` with `underline_link(spots, (block, top), link, thickness, out)`. For each `SpotKind::Text` spot it pushes a solid `Quad` per run at `line.top + line.height - 2 * thickness`, which is where the grid's underline goes (`paint/brush/mod.rs`, `decorate`).
- Move the grid's underline thickness, `(font_size / 14).round().max(1)`, into `theme::underline_thickness`, and use it in both `brush::decorate` and the chat, so the two underlines always match.
- Add `hovered_link: Option<(u64, usize)>` (block id, link index) to `ChatCanvas`. In `ChatPainter::paint_view`, after `draw_placed`, a new `self.underline(...)` draws the underline for that block if it is among `placed`, before `cut` clips everything to the open cells. While a fold is animating (`folds.active(now)`) it draws nothing.
- In `shell/pointer/chat.rs`, add `Shell::chat_link_hover() -> Option<(u64, usize)>`, read from `pointer.chat_hover`. Add a matching field to `ChatInputs` in `shell/refresh.rs`, set in `chat_inputs` and passed on by `chat_of`. Also update the two `ChatCanvas` literals in `chat/tests.rs` (`hovered_link: None`).

The frame request is already correct: `point_chat` marks the shell dirty exactly when the lit link changes.

## Hand cursor over every link

In `app/chat_links.rs`, `hovers_link()` will also match `HoverTarget::ChannelQueueLink(_)` and `HoverTarget::HostLink(_)`, and its doc will say it covers every link. With that, `cursor_icon` shows the hand over the QUEUE agent code, the detail's Agent link, the merge links and HOST links, and any future grid link that uses those targets. Over the native chat, `chat_cursor` still decides first, so the existing test that "the terminal UI hears nothing over the chat" still holds.

## One link style for the terminal UI

Add two functions to `aura-ui-widgets/src/design.rs`, the design module the docs call the source of color roles:

```rust
/// A link: `rest` until the pointer is on it, then underlined.
pub fn link_style(rest: Style, hovered: bool) -> Style
/// An agent link: `rest` at rest, the accent (`success`) and underlined under the pointer.
pub fn agent_link_style(theme: &Theme, rest: Style, hovered: bool) -> Style
```

These replace the inline styles in `components/info/layout.rs` (`lay_out_link`, `lay_out_link_fact`) and in `renderer/channel_queue/rows.rs` (`code()`, which drops its now-unused `fill` argument). The output is identical, which the existing QUEUE and Info tests check. `rows.rs` is at 496 lines, and this change shortens it.

## Tests

- `text/rich/tests.rs`: one run for a link on a single line; one run per line for a link wrapped by a narrow width, the runs together covering the link's text; no runs for a link index that doesn't exist.
- New `chat/hover/tests.rs`, which builds an `App` with `SetAgents` (`RUS207`) and a reply holding a web link and `RUS207`:
  - With no hover, no underline quad.
  - Hovering the web link adds thin quads under its x range in the muted color.
  - Hovering the agent code adds them in the accent.
  - Hovering one link never underlines the other.
- `shell/pointer/tests/native_hover.rs`: after `pointer_moved` onto a link and a frame, the scene has the extra underline quad, and moving back onto text removes it.
- `renderer/tests/channel_queue_agents.rs`: `app.hovers_link()` is true on the QUEUE agent code and on the detail's Agent link, and false on the entry's title and on an agent the app can't open.
- `design.rs` unit tests: `link_style` and `agent_link_style` at rest and hovered.

## Docs and checks

- `STYLEGUIDE.md`: under Links / Agent codes, say that the desktop chat underlines the hovered link in its own color and that every link shows the hand cursor. Point to `design::link_style` / `agent_link_style` as the shared styles.
- Add `repos/aura-harness/changelog.d/hover-effect-on-agent-links-rus350.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop` and `bash scripts/check_file_size.sh`, then `git_ship`.

## Decisions

- **Hover look.** It is an underline, in the link's own color, plus the hand cursor. This matches the terminal chat and QUEUE. There is no fill or tooltip, since the existing tests already rule out a hover label.
- **Which links get the underline in the desktop chat.** All links get it, not only agent codes, because the terminal chat underlines every link the same way.
- **Rows that open an agent.** MEMBERS, TASKS and to-do rows keep their row hover fill and are not turned into links.
