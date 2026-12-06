---
name: Light the merge runner and supervisor rows in MEMBERS when clicked
overview: Clicking the merge runner or supervisor in a channel's MEMBERS panel opens its panel but leaves the highlight on the previous member, because the highlight only follows the agent whose chat is on screen. Make the highlight follow the programmed row whose panel is open, in the terminal UI and the desktop alike.
created_at: 2026-12-05T04:46:51Z
author: fa2261ccf5197e59a9f02f2745ba73686a38cd991de09dc05da607c342abc271
model: claude/claude-opus-5-5
machine: aura-rus446-fa22
todos:
- id: branch
  content: git_start_task for the members highlight fix
  status: pending
- id: lit-method
  content: Add App::lit_channel_member (open programmed panel first, else active agent's shown member)
  status: pending
- id: renderer
  content: Use lit_channel_member in renderer/channel_side.rs rows_on_screen
  status: pending
- id: tests
  content: 'Extend system_members tests: supervisor, runner, Esc back to coordinator, other channel''s runner panel'
  status: pending
- id: verify-ship
  content: Changelog fragment, fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check, git_ship
  status: pending
---

# Light the merge runner and supervisor rows in MEMBERS when clicked

Clicking the merge runner or supervisor in a channel's MEMBERS panel opens its panel but leaves the highlight on the previous member, because the highlight only follows the agent whose chat is on screen. Make the highlight follow the programmed row whose panel is open, in the terminal UI and the desktop alike.

## Todos

- [ ] git_start_task for the members highlight fix
- [ ] Add App::lit_channel_member (open programmed panel first, else active agent's shown member)
- [ ] Use lit_channel_member in renderer/channel_side.rs rows_on_screen
- [ ] Extend system_members tests: supervisor, runner, Esc back to coordinator, other channel's runner panel
- [ ] Changelog fragment, fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Why the row doesn't light up

MEMBERS draws one row as selected, and `rows_on_screen` in `crates/ui/aura-ui-terminal/src/renderer/channel_side.rs` picks it as the member whose id is the active agent (or the folded member it hides under). A normal member's click switches the active agent to it (`open_channel_member` in `app/apps/channel_member_chat.rs`), so its row lights.

A programmed row has no chat. Its click opens a panel over the chat instead: the merge runner opens `DetailView::MergeRunner` for the channel (`open_merge_runner`), the supervisor opens `DetailView::Instance(code)` (`open_instance_code`). The active agent never changes, so the highlight stays on the coordinator or the member chat that was open before. `select_channel_member` does move `member_selected`, but that index only drives scrolling, not the highlight.

The desktop paints MEMBERS from the `ListView` the terminal renderer records through `draw_rows`, so a fix in the renderer serves both front ends.

## The fix

Add one App method next to `member_chat`, `lit_channel_member()`, that says which MEMBERS row is lit:

- When a programmed row's panel is over the chat, that row: the merge runner row (its `system` is `MergeRunner`) while `runner_panel()` is open on the open channel's id, or the supervisor's row (or any programmed row) whose `code` matches `instance_panel()`.
- Otherwise, as today, the active agent's member mapped through `shown_channel_member_of`.

`rows_on_screen` uses it instead of computing `lit` itself. Closing the panel (Esc, its close button, opening another member) clears the detail view, so the highlight returns to the agent in the chat with no extra state. A runner panel opened from AGENTS or the QUEUE tab for the open channel lights the runner row too, which is the same thing on screen and is intended.

Nothing else changes: the click still opens the same panel, the side tab stays on MEMBERS, and the active agent is untouched (the existing test in `renderer/tests/system_members.rs` keeps asserting that).

## Tests

Extend `renderer/tests/system_members.rs`, which already clicks both rows:

- After clicking `supervisor`, render again and read the MEMBERS list from `app.pane_views()`: the supervisor's item is `CellState::Selected` and the coordinator's is not.
- After clicking `merge-runner`, the runner's item is selected and the supervisor's is not.
- After Esc closes the runner panel, the coordinator's row (the agent in the chat) is selected again.

Add a unit-level case for `lit_channel_member` covering a runner panel open on another channel, which must not light this channel's runner row.

## Checks

Run `cargo test -p aura-ui-terminal --lib system_members` and `cargo test -p aura-desktop --lib programmed`, then `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings` and the file-size script, add a changelog fragment under `repos/aura-harness/changelog.d/`, and ship.
