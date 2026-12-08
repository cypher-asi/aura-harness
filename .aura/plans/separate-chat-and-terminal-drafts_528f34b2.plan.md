---
name: Separate chat and terminal drafts
overview: Give each agent two drafts, a chat message and a terminal command, so switching between CHAT and TERMINAL (or between agents on either) never carries text across and never loses it. The fix lives in aura-ui-terminal's App, which the desktop window also runs, with regression tests in both crates.
created_at: 2026-12-06T04:09:54Z
author: e5b882e0ec9aa12b6ef2ef90dfe4a1505795560bcc613664bb7b1015eec0ae52
model: claude/claude-opus-5-5
machine: aura-rus575-e5b8
todos:
- id: branch
  content: Start a fresh branch with git_start_task
  status: pending
- id: module
  content: Add app/chat_drafts with DraftKind, AgentDrafts and switch_draft_kind; add InputState.aside
  status: pending
- id: tab-switch
  content: Call switch_draft_kind from set_chat_tab; update restore_chat_tab docs
  status: pending
- id: agent-switch
  content: Make AgentSwitch.drafts per-kind and rework swap_draft/show_agent_chat to move aside with its agent
  status: pending
- id: tui-tests
  content: Add regression tests in app/chat_drafts/tests.rs and fix any old carry-over assertions
  status: pending
- id: desktop-test
  content: Add aura-desktop pointer test terminal_draft.rs switching CHAT to TERMINAL and back
  status: pending
- id: changelog
  content: Write the changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests for both crates and the file-size check
  status: pending
- id: ship
  content: Ship with git_ship
  status: pending
---

# Separate chat and terminal drafts

Give each agent two drafts, a chat message and a terminal command, so switching between CHAT and TERMINAL (or between agents on either) never carries text across and never loses it. The fix lives in aura-ui-terminal's App, which the desktop window also runs, with regression tests in both crates.

## Todos

- [ ] Start a fresh branch with git_start_task
- [ ] Add app/chat_drafts with DraftKind, AgentDrafts and switch_draft_kind; add InputState.aside
- [ ] Call switch_draft_kind from set_chat_tab; update restore_chat_tab docs
- [ ] Make AgentSwitch.drafts per-kind and rework swap_draft/show_agent_chat to move aside with its agent
- [ ] Add regression tests in app/chat_drafts/tests.rs and fix any old carry-over assertions
- [ ] Add aura-desktop pointer test terminal_draft.rs switching CHAT to TERMINAL and back
- [ ] Write the changelog.d entry
- [ ] Run fmt, clippy -D warnings, tests for both crates and the file-size check
- [ ] Ship with git_ship

<!-- end of generated header: edit below -->

## Why the text follows you today

The desktop window runs one `aura_ui_terminal::App` per window tab (`crates/surface/aura-desktop/src/tab.rs`), so the desktop and the terminal UI share the bug and the fix. The App has a single input buffer, `InputState.text` with its cursor and images (`crates/ui/aura-ui-terminal/src/app/input_state.rs`). CHAT and TERMINAL are only views of the chat panel: `App::set_chat_tab` in `app/chat_tabs/mod.rs` flips `terminal_mode` and resets the history cursor, and never touches the text. So whatever is typed on CHAT is still in the buffer on TERMINAL, and Enter there would run it as a shell command.

Agent switching already keeps one draft per agent (`AgentSwitch.drafts: HashMap<String, queue_panel::Draft>`, swapped in `App::swap_draft` in `app/agent_views.rs`). It stores one draft per agent, not one per prompt, so a chat draft and a terminal draft of the same agent overwrite each other. Switching between two chats or two terminals of different agents already works and must keep working.

## The fix: one draft per prompt, per agent

A new module `app/chat_drafts/` (`mod.rs` plus `tests.rs`) owns the idea:

```rust
/// What a chat tab's input line types: a message (CHAT, GRAPH, TIME,
/// LOG, SWARM) or a shell command (TERMINAL).
pub(crate) enum DraftKind { Message, Command }

/// An agent's drafts that are not in the input line.
#[derive(Debug, Default)]
pub(crate) struct AgentDrafts { message: Draft, command: Draft }
```

`DraftKind::of(ChatTab)` maps TERMINAL to `Command` and every other tab to `Message`. `AgentDrafts` gets `take(kind)`, `put(kind, draft)` and `is_empty()`. `put` keeps a waiting draft when it is handed an empty one, which only happens after a login or other prompt held the input (see below); in the normal flow the slot being put is always empty, so a cleared draft stays cleared.

`InputState` gains `aside: AgentDrafts`: the on-screen agent's drafts for the prompts not in the input line. The invariant is that the input holds the draft of the current tab's kind and `aside` holds the other.

- **Tab switch.** `set_chat_tab` calls a new `App::switch_draft_kind(from, to)` before it changes any state. When the kind changes and no prompt answer holds the input (`input_is_prompt_answer`), it gives up a queued-message or plan edit the same way an agent switch does (`cancel_queue_edit`, `drop_parked_edit`, `stop_review_edit`), puts `take_draft` into `aside` under the old kind, `restore_draft`s the new kind from `aside`, and drops what followed the old text: input selection and drag, the wheel's `input_view`, the slash menu, the mention menu and both history cursors. This one choke point covers every route: tab clicks, Alt+arrows, `$`, Esc and Backspace on TERMINAL, `/logs`, opening a channel, and BENCH putting tabs away.
- **Agent switch.** `AgentSwitch.drafts` becomes `HashMap<String, AgentDrafts>`. `swap_draft` puts the input into `aside` under the current tab's kind, swaps the whole `aside` with the incoming agent's entry, and restores the current kind from it. `apply_active_agent` then calls `restore_chat_tab`, which runs `switch_draft_kind`, so the incoming agent ends up with the right draft for its own tab. Channel picks keep moving with the agent as today. They only ever belong to the message draft, because the terminal filters channel mentions and never sends picks.
- **Prompt answers.** While a prompt holds the input, `show_agent_chat` still moves `aside` with its agent but leaves the input alone, as it does today, so no draft is lost or shown to the wrong agent.

Doc comments that say the input holds the draft "typed under this tab" (`restore_chat_tab`, `AgentSwitch.drafts`, `Draft`, the module docs of `agent_views.rs` and `agent_switch.rs`) are updated to describe two drafts per agent.

## Tests

The terminal UI tests go in `app/chat_drafts/tests.rs`, driving keys through `handle_key` and switches through `UiCommand::SetActiveAgent`:

- A message typed on CHAT is not in the TERMINAL input. A command typed there is not in CHAT's input when you go back, CHAT shows its own draft with the cursor where it was left, and TERMINAL shows its command again.
- Leaving TERMINAL with Esc and coming back with `$` keeps the command.
- With two agents, each keeps both drafts across agent switches made from either tab, which covers two chats and two terminals.
- GRAPH and LOG share CHAT's message draft.
- A queued-message edit is cancelled, not carried, when the tab switches to TERMINAL.

The existing tests `a_draft_comes_back_with_the_tab_it_was_typed_on` and `each_agent_gets_back_the_draft_it_was_left_with` in `app/chat_tabs/tests.rs` should pass unchanged. If one asserts the old carry-over, update it to the new behavior.

The desktop gets `shell/pointer/tests/terminal_draft.rs`, registered in `pointer/tests/mod.rs`. It seeds a stage, types a message, clicks the TERMINAL panel tab (`stage.shell.chrome.spot(PaneTab::Chat(ChatTab::Terminal))` then `stage.drag(tab, tab)`, as `window.rs` does), and asserts the input is empty. It then types a command, clicks CHAT, and checks the message is back and the command is gone, and finally checks TERMINAL again shows the command.

## Shipping

Work starts with `git_start_task` on a fresh branch. A changelog entry goes in `repos/aura-harness/changelog.d/<branch tail>.md` under Fixed. The checks, run from `repos/aura-harness`, are:

- `cargo fmt --all`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal --lib`
- `cargo test -p aura-desktop --lib`
- `bash scripts/check_file_size.sh`

Then `git_ship`. RUS572 may touch terminal input rendering nearby; this change stays in app state, not rendering, and the merge queue flags any overlap.
