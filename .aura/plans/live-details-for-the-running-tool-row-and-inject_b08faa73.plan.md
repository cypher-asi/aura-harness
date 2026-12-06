---
name: Live details for the running tool row and injected message rows
overview: 'Make the working line ("Running run_command… · no output 4m 36s") and the injected-message line ("✉ COO7: … · added to the running turn") open their details inline, the way step groups, steps, inbox messages and the running thought already do, in both the terminal UI and the desktop''s native chat.'
created_at: 2026-12-06T02:21:07Z
author: a7effed9ef812ba89fe7b220fc2382a705fd1f42a3a18c155e0d923656908061
model: claude/claude-opus-5-5
machine: aura-rus542-a7ef
todos:
- id: shared-types
  content: Add MailDelivery/SteeredMail, UiCommand::MailSteered, ToolRow/HostedChat::tool, ChatAction::ToggleRunningTool, ToggleTarget::RunningTool
  status: pending
- id: app-mail
  content: aura-app follow_up.rs sends MailSteered; update follow_ups tests
  status: pending
- id: chat-mail
  content: Message::mail + inbox fold with delivery suffix and facts in grid and doc; stream.rs handler; tests
  status: pending
- id: terminal-tool
  content: running_tool_fold/toggle, working line RunningTool target, host_chat action and hand-over; tests
  status: pending
- id: tool-body
  content: 'Open tool step body: tool name, folder, No output yet., 200 live lines with earlier note; update tests'
  status: pending
- id: desktop
  content: Desktop tail spot + ChatHit::RunningTool + fold motion; native running tool and mail tests
  status: pending
- id: docs-gates-ship
  content: COLLAPSIBLES.md, changelog entry, fmt/clippy/tests/file-size, git_ship
  status: pending
---

# Live details for the running tool row and injected message rows

Make the working line ("Running run_command… · no output 4m 36s") and the injected-message line ("✉ COO7: … · added to the running turn") open their details inline, the way step groups, steps, inbox messages and the running thought already do, in both the terminal UI and the desktop's native chat.

## Todos

- [ ] Add MailDelivery/SteeredMail, UiCommand::MailSteered, ToolRow/HostedChat::tool, ChatAction::ToggleRunningTool, ToggleTarget::RunningTool
- [ ] aura-app follow_up.rs sends MailSteered; update follow_ups tests
- [ ] Message::mail + inbox fold with delivery suffix and facts in grid and doc; stream.rs handler; tests
- [ ] running_tool_fold/toggle, working line RunningTool target, host_chat action and hand-over; tests
- [ ] Open tool step body: tool name, folder, No output yet., 200 live lines with earlier note; update tests
- [ ] Desktop tail spot + ChatHit::RunningTool + fold motion; native running tool and mail tests
- [ ] COLLAPSIBLES.md, changelog entry, fmt/clippy/tests/file-size, git_ship

<!-- end of generated header: edit below -->

## How it works today

The working line is the first row of the chat's live tail (`renderer/chat_panel/live_tail.rs`). In the terminal a click on it opens the turn's kernel records (`ToggleTarget::TurnRecords` in `renderer/chat_panel/rows.rs`); in the desktop's native chat the tail's only clickable row is `show all thinking` (`aura-desktop/src/chat/paint/tail.rs`, `ThoughtSpot`), so a click on the working line does nothing.

Live tool output already reaches the UI: `UiCommand::ToolOutput` pushes chunks into `ToolStep::live`, a `LiveOutput` that keeps the last 64 KB. An open running step shows its command and the last 20 lines of that output (`renderer/activity/tool.rs`, `push_live_output`), but nothing says "no output yet", the working folder only shows when the call passes `cwd`, and the tool's name is hidden behind its label.

The injected-message row is a plain system line. `aura-app/src/event_loop/inbox/follow_up.rs` sends `system_message(format!("{shown} · {how}"))`, so the UI never gets the message itself. Messages delivered to an idle agent arrive as the full inbox prompt and already fold inline: a chevron headline that opens to the body (`renderer/chat_lines/inbox.rs`, `doc/inbox.rs`, `Element::Inbox` on the desktop, `ChatAction::ToggleGroup`).

Every collapsible in the chat opens inline with the one fold motion (`COLLAPSIBLES.md`). The terminal transcript has no keyboard row selection; it uses mouse clicks on rows and `Ctrl+O` for all steps.

## Decisions

- **Inline, not a panel.** Both rows open inline in the conversation, like `show all thinking`, step groups and inbox messages, so the expand style, fold motion and keys stay the same. No new modal or detail view.
- **Running tool row.** A click on the working line while a tool call runs opens that step and the group it is in, and a second click folds them, exactly as `show all thinking` does for the running thought. Because the step itself is opened, it stays open when the call ends and then shows what any open finished step shows. Nothing pops over the chat on completion. While a model thinks, or a typed shell command runs, the working line keeps opening the turn's records.
- **What an open tool step shows** (running or finished, so they stay the same): a first line `tool: <name>`, then policy, then the input. For `run_command` that is the whole command and a how line that always names the folder, `in the workspace root` when the call gives none. Then the output: while it runs, up to 200 of its latest lines, the same cap as a finished result, with a muted `… earlier output not shown` line when more were printed, or a plain `No output yet.` while it has printed nothing and isn't awaiting approval. Once it ends, its result. The 64 KB `LiveOutput` cap stays the limit on what's kept.
- **Injected message.** The app sends the whole inbox prompt with how it was delivered, and the chat shows it as an inbox message that folds: `▸ COO7: PQ hardening Phases 2-6 · added to the running turn`. Opened, it shows a muted facts line (`From COO7, coordinator · delivery: inject · arrived 14:02:33`) and then the whole body. It's a system-role message, so it doesn't start a new turn in the chat. The step count, turn footer and `turn_started_ms` stay as they are.
- **Attachments.** Peer inbox mail carries no attachments today: `send_to_agent`'s `attachments` aren't forwarded on the peer path (`inbox/hooks.rs`, `send_to_peer`). The details show the body as sent. Forwarding attachments between agents is out of scope.
- **zui.** The desktop work stays in the native chat (blocks, tail spots and the fold motion), so it needs no new zui component.

## Phase 1: Shared types (done first, by me)

- In `aura-ui/src/events/views/mail.rs`, add `MailDelivery { Injected, Waiting, Interrupted }` with `mode()` (`inject` or `interrupt`) and `outcome()`. The outcome texts move here from `follow_up.rs` (`added to the running turn`, `its turn couldn't take it now, so it waits for the turn to end`, `stopped the running turn to run this now`). Also add `SteeredMail { prompt: String, delivery: MailDelivery }`, and export both from `events/mod.rs`.
- In `aura-ui/src/events/command.rs`, add `UiCommand::MailSteered(SteeredMail)` next to `UserSteered`. Drop a blank separator line so the file stays at or under 500 lines.
- In `aura-ui-terminal/src/view/chat/mod.rs`, add `ToolRow { row, block }`, a `HostedChat::tool: Option<ToolRow>` field and `ChatAction::ToggleRunningTool { block }`, documented like `ThoughtRow` and `ToggleThought`.
- In `aura-ui-terminal/src/app/hit_targets.rs`, add `ToggleTarget::RunningTool(u64)`, keyed by the running tool's block.

## Phase 2: Injected message, app side

- In `follow_up.rs`, replace `chat_line` with `mail_line(state, to, prompt, delivery)`, which sends `UiCommand::MailSteered`. `inject` sends `Injected` or `Waiting` and `interrupt` sends `Interrupted`. Remove the three string constants and the now-unused `shown` parameters; `deliver_busy` keeps `shown` for its log line.
- In `event_loop/tests/follow_ups.rs`, update the `chat_lines` helper to read `MailSteered` (`✉ <first prompt line> · <outcome>`) as well as `ShowMessage`, so the existing assertions keep holding. Add an assertion that the injected command carries the whole prompt, including `KEEP_TABS`, and the right delivery.

## Phase 3: Injected message, chat side

- In `aura-ui-widgets/src/components/message/`, add a `delivery: Option<MailDelivery>` field and `Message::mail(prompt, delivery)` (system role, content is the prompt, folded). `inbox_fold()` accepts a message with a delivery whatever its role; others are unchanged. `mail_delivery()` returns it. Move `inbox_fold`, `harness_notice` and the new constructor into `message/inbox.rs` so `mod.rs` stays under 500 lines, and update the manual `Clone`.
- In `app/commands/stream.rs`, handle `MailSteered` by `add_message(Message::mail(..))`. A reply still streaming goes on into the reply above it, as system lines do now.
- In `renderer/chat_lines/inbox.rs`, add a muted ` · <outcome>` span after the headline when the message has a delivery. When it's open, put the facts line before the body, from a pure `delivery_facts(sender, delivery, at)` that the tests call with a fixed time. In `renderer/chat_lines/doc/inbox.rs`, do the same for the desktop: the suffix span in `Element::Inbox` and the facts as a muted `Element::Paragraph` before the body.
- Tests: the command adds one folded block whose headline ends with the outcome. A click (`ToggleTarget::Step`) and `ChatAction::ToggleGroup` open it to the facts and the whole body. `Ctrl+O` opens and folds it with everything else. The step numbering of the turn around it doesn't restart, and the doc builder emits the suffix and the facts.

## Phase 4: Running tool, terminal and App

- In `app/running_thought.rs` (`app/mod.rs` is at 500 lines, so no new module), add `RunningToolFold { id, block, open }`, `App::running_tool_fold()` and `App::toggle_running_tool(block)`. They mirror `running_thought` and `toggle_running_thought`: a stale block does nothing, opening sets the step expanded and `group_open[block] = true`, and folding unsets the step and removes the group override. Share `thought_shown` as `step_shown`.
- In `live_tail.rs`, add `LiveTail::tool_row: Option<ToolToggle>` (row 0) while a tool call runs. In `rows.rs`, `push_tail_toggles` then gives the working line `ToggleTarget::RunningTool(block)` with its open state, and `TurnRecords` otherwise, so hover lighting comes for free.
- In `chat_hits.rs`, route `ToggleTarget::RunningTool` to `toggle_running_tool`. In `host_chat.rs`, route `ChatAction::ToggleRunningTool` there too, and hand `HostedChat::tool` over from `chat_panel/mod.rs`. Pass the tail rows as one small struct instead of the `(tail, thought)` pair.
- In `renderer/activity/tool.rs` and `args.rs`: add the `tool: <name>` line, `in the workspace root` when no `cwd` or `working_dir` is given, `LIVE_OUTPUT_LINES = MAX_RESULT_LINES` with the earlier-output note (`live.tail(max + 1)`), and `No output yet.`.
- Tests: a click on the working line, through `toggle_activity_at` at its screen row, opens the running step and its group and shows its command, folder and `No output yet.`. Output that arrives then appears. A second click folds. After `CompleteTool`, the step is still open and shows its result, the same lines an open finished step draws. While thinking, the working line still targets `TurnRecords`. Update existing expanded-step tests for the new `tool:` and folder lines.

## Phase 5: Running tool, desktop

- In `chat/paint/tail.rs`, generalise `ThoughtSpot` into a `TailSpot` holding a rect and the `ChatHit` it gives. `TailPainted` gets `thought` and `tool` spots, built from `HostedChat::thought` and `HostedChat::tool`.
- In `chat/hits.rs`, add `ChatHit::RunningTool { block }` mapping to `ChatAction::ToggleRunningTool`. `chat/paint.rs` checks both tail spots in `hit`, and `chat/paint/probe.rs` gains `tool_point()`.
- In `shell/pointer/chat.rs`, add `ToggleRunningTool` to the actions that start `painter.chat_mut().fold(block)`.
- Add `tool: None` to the `HostedChat` literals in `chat/scroll/tests.rs` and `chat/flash_tests.rs`.
- Tests: add `shell/pointer/tests/native_running_tool.rs`. A running `run_command` click on the working line shows the command and `No output yet.` in `shown_text`; a `ToolOutput` chunk then shows; after `CompleteTool` the result shows; a second click on the tail folds. Add a case to `chat/inbox/tests.rs` where a `MailSteered` block opens on click and shows the facts and the body.

## Phase 6: Docs and gates

- Add the working line's running tool and the injected message to `aura-ui-terminal/COLLAPSIBLES.md`'s index.
- Add `repos/aura-harness/changelog.d/click-running-tool-injected-message-rows-rus542.md`.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-widgets -p aura-ui-terminal -p aura-app -p aura-desktop` and `bash scripts/check_file_size.sh`. Then `git_ship`.

## What could go wrong

- Adding the `tool:` and folder lines to every open step changes existing expanded-step and golden expectations. These are updated as intended changes, not suppressed.
- Opening a long group with the running step draws every step header, as `show all thinking` already does; the chat follows its end, so the running step stays in view.
- Files near the 500-line limit (`command.rs`, `message/mod.rs`, `app/mod.rs`, `chat/paint.rs`) are handled as described: no new module in `app/mod.rs`, and code moves out of `message/mod.rs`.
