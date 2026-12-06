---
name: Close member hover card gaps
overview: Make a member's row and hover card show the same task, keeping the last one marked done after a report, and send every channel member's saved todo list to the UI at startup so cards show todos straight after a restart.
created_at: 2026-12-05T02:45:04Z
author: 9fdd144d4249eb9f2ef31fc1f623e35c6dcdca359530f574aad37fb9f2a63e0d
model: claude/claude-opus-5-5
machine: aura-rus440-9fdd
todos:
- id: base
  content: Fetch and merge RUS433's branch (or main if landed) into my branch
  status: pending
- id: ui-model
  content: 'aura-ui: MemberTaskView::done, shared shown_title rule, DONE_MARK, card fallback, tests'
  status: pending
- id: terminal
  content: 'aura-ui-terminal: row label and card title use the shared rule with the done mark, renderer tests'
  status: pending
- id: inbox-finished
  content: 'aura-app inbox: keep and save each member''s last finished assignment, fill done tasks, tests'
  status: pending
- id: checkpoint-todos
  content: 'aura-agent: Checkpoints::load_current_todos with tests'
  status: pending
- id: startup-todos
  content: 'aura-app: Step::MemberTodos sends channel members'' saved todos at startup, test'
  status: pending
- id: desktop-literals
  content: Update MemberTaskView literals in aura-desktop snapshots
  status: pending
- id: docs
  content: design-system.md decision and behavior, STYLEGUIDE.md, changelog fragment
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, check_file_size.sh, crate tests, git_ship
  status: pending
---

# Close member hover card gaps

Make a member's row and hover card show the same task, keeping the last one marked done after a report, and send every channel member's saved todo list to the UI at startup so cards show todos straight after a restart.

## Todos

- [ ] Fetch and merge RUS433's branch (or main if landed) into my branch
- [ ] aura-ui: MemberTaskView::done, shared shown_title rule, DONE_MARK, card fallback, tests
- [ ] aura-ui-terminal: row label and card title use the shared rule with the done mark, renderer tests
- [ ] aura-app inbox: keep and save each member's last finished assignment, fill done tasks, tests
- [ ] aura-agent: Checkpoints::load_current_todos with tests
- [ ] aura-app: Step::MemberTodos sends channel members' saved todos at startup, test
- [ ] Update MemberTaskView literals in aura-desktop snapshots
- [ ] design-system.md decision and behavior, STYLEGUIDE.md, changelog fragment
- [ ] fmt, clippy -D warnings, check_file_size.sh, crate tests, git_ship

<!-- end of generated header: edit below -->

## Where the work starts

RUS433's branch `aura/member-hover-card-in-members-panel-rus433` has not landed on main yet; my branch `aura/close-member-hover-card-gaps-rus440` is off main. The first build step is `git fetch` and then a merge: `origin/main` if the RUS433 branch has landed by then, otherwise `origin/aura/member-hover-card-in-members-panel-rus433` into my branch. I stay on the current branch, which is already this task's. All paths below are under `repos/aura-harness/`.

## Gap 1: the row and the card disagree after a report

Today the row's second line reads the registry title (`AgentSummary::title`, set by `title_member` in `inbox/assignments.rs` when work is assigned and never cleared). The card reads `AgentSummary::task`, which `channels/member_tasks.rs` fills only while the member owes the assignment (`Inbox::assigned_tasks`). After the report, the card says `No task` while the row still shows the title.

**Decision: both keep the last task, marked done.** The row has always shown what a member last worked on. Clearing it would turn every idle member's row into `Idle` and lose that at a glance. The title is also the chat's title, so clearing it in the registry would rename the member in every list. I will record this in `docs/design-system.md`.

How it works:

- `aura_ui::member_card::MemberTaskView` gains `done: bool` (`serde(default)`, not written when false): the member reported this task finished and owes nothing on it.
- The rule for which task to show moves into `aura_ui::member_card`, so the row and the card read the same thing. A new `shown_title(member) -> Option<(&str, bool)>` returns the task the app sent when it has a title or description. Otherwise it returns what the row always fell back on, `title` or else `subtitle`, not done. `MemberCard::new` uses the same fallback (title, no description), which drops RUS433's subagent-only rule. A new `DONE_MARK` (`✓`) is defined there too.
- `renderer/channel_side.rs`: `task_title` is replaced by a label built from `shown_title`, written as `✓ Footer` when done. Rotation and the resting line both use it. This file is at 466 lines, so the change has to stay small; moving the rule out helps.
- `renderer/member_card.rs`: when the task is done, the title line starts with the completed todo marker in its color (`plans::marker` and `marker_color` for `TodoState::Completed`), followed by the bold title.
- App side, in `event_loop/inbox`: `InboxState` gains `finished: HashMap<AgentId, (String, String)>`, each member's last assignment it reported finished, as subject and brief. It is set in `answers.rs` `reply` for an `InboxKind::Assignment` whose outcome is ok. A stopped one removes the entry, so the row and card fall back to the bare title together. `Inbox::finished_tasks()` reads it. It is saved like `reports`: a `finished` vector on `SavedThreads` in `saved/file.rs` (`serde(default)`, capped at `MAX_THREADS`, counted in `sizes`), with save and restore in `saved/snapshot.rs` next to `reports`.
- `channels/member_tasks.rs` `fill` and `apply`: the owed assignment comes first (not done), otherwise the finished one with `done: true`.
- Every `MemberTaskView { .. }` literal gets the new field: the aura-ui tests, the renderer tests, `aura-desktop/src/shell/snapshot/member_card.rs` and member_tasks.

## Gap 2: todos missing after a restart

The UI keeps each agent's todos in its view's HUD (`App::hud_of`), filled by `UiCommand::SetTodos` for that agent. At startup only the agent on screen gets its session sent (`startup.rs`, `Step::Panels`). Other members' lists arrive only when they change or when their chat is opened, which loads the session.

How it works:

- `aura-agent/src/checkpoint.rs` gains `Checkpoints::load_current_todos(agent) -> Option<Vec<TodoItem>>`. It parses only `version` and `todos` from the current checkpoint; serde skips `messages`. The version check is the same as `load`.
- A new `event_loop/member_todos.rs` adds `send_member_todos(state)`. It lists channel members with `channels::channel_summaries`, skipping unparsable ids (programmed rows) and the agent on screen. It also skips members with work running (`hub.is_running` or `cloud.is_running`), since their turn sends fresher lists. It takes the list from `state.idle` when the session is loaded, and otherwise reads checkpoints in one `spawn_blocking` from `hub.factory.checkpoints`, which also holds cloud agents' copies. It sends `SetTodos(todo_views(..))` through `AgentUi` for each non-empty list.
- `startup.rs` gains `Step::MemberTodos` right after `Step::Panels`, with its doc and the invariants list updated. The order assertion in `tests/startup_steps.rs` changes to match.
- The UI needs no change: an off-screen `SetTodos` already fills that agent's HUD, and RUS433's renderer tests show the card reading it.

## Tests

- aura-ui `member_card` tests: a done task keeps its title, description and `done`. A member with only a title shows it on the card, not done. `shown_title` agrees with the card. Update RUS433's "only a subagent's" case.
- aura-ui-terminal `renderer/tests/member_card.rs`: a member whose task is done shows `✓ Member hover card` on its row and on its card. A member with a title but no task shows the same title in both.
- aura-app `inbox/tests/member_tasks.rs`: a finished report moves the task to `finished_tasks`, `apply` marks it done, a new assignment shows over it not done, and a stopped one (`give_up_seen`) clears it. Existing helpers in `inbox/tests/answers.rs` drive the report.
- aura-app `inbox/saved/tests.rs`: finished tasks survive a save and restore, and an older file reads none.
- aura-agent `checkpoint.rs`: `load_current_todos` returns the saved list, and `None` with no checkpoint.
- aura-app: a new test in `tests/startup_steps.rs` (or a sibling module listed in `tests/mod.rs`). It saves a checkpoint with todos for a channel member, runs the startup steps, and asserts `SetTodos` addressed to that member with those todos.

## Docs, checks and shipping

- `docs/design-system.md`: rewrite the MEMBERS card bullet's end ("once the member reports, it has no task…" and "after a restart a member's todos show once…"). Add the done mark and the shared rule to the `MemberCard` entry, with the decision and why. Check `aura-ui-terminal/STYLEGUIDE.md`'s member card section for the same sentences.
- Changelog: `changelog.d/close-member-hover-card-gaps-rus440.md`.
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, and `cargo test` for `aura-ui`, `aura-ui-terminal`, `aura-agent`, `aura-app` and `aura-desktop`, from `repos/aura-harness`. Then `git_ship`.

## What could go wrong

- channel_side.rs and the inbox files are close to 500 lines. If one goes over, the new helper moves into its own file.
- Startup reads one checkpoint per idle channel member. Parsing skips messages, but each file is still scanned once, off the async threads, while a waiting UI event holds until the step ends. This is acceptable for channel-sized member counts.
