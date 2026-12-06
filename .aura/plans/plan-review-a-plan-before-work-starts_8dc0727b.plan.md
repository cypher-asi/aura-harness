---
name: '/plan: review a plan before work starts'
overview: 'Make `/plan <request>` in a coordinator''s chat go through the coordinator''s `assign` as usual, but with the member stopping after its plan. The plan then waits in the coordinator chat until the user proceeds (as written or edited) or cancels. Plain messages keep planning and building with no stop. The work ships in two phases: first the harness and coordinator side, then the chat UI.'
created_at: 2026-12-05T20:28:20Z
author: 2bea9b53bd248916c19d6a207a52c9c6f8bd86b1afe8d44d0fdee13c148a82fc
model: claude/claude-opus-5-5
machine: aura-rus477-2bea
todos:
- id: p1-types
  content: 'Phase 1: add PlanReviewView, PlanReviewAnswer, PlanDecision, plan_request helpers, ChannelCommand::PlanReviews and UiEvent::ReviewPlan in aura-ui'
  status: pending
- id: p1-report-line
  content: 'Phase 1: add task_cancelled_line and apply it in aura-exec-tools todo reports, with tests'
  status: pending
- id: p1-flow
  content: 'Phase 1: add Stage::Reviewing, review mark, AwaitReview, approve and saved-flow support in factory/flow and saved.rs, with tests'
  status: pending
- id: p1-prompts
  content: 'Phase 1: add Build::AfterReview, plan_build, plan-ready note, FACTORY_RULES and COORDINATOR_RULES text'
  status: pending
- id: p1-assign
  content: 'Phase 1: add plan_only to assign (schema, /plan-turn enforcement, brief note) and route withdraw of a reviewing member to CancelReview'
  status: pending
- id: p1-review-loop
  content: 'Phase 1: add factory/review module (plan_ready, proceed, cancel, sync_ui), hooks, run.rs sync, places.rs, stalls skip and state_word'
  status: pending
- id: p1-route
  content: 'Phase 1: route PlanInChannel text to the coordinator as /plan, update the UI notice and preview key, store reviews in the terminal App'
  status: pending
- id: p1-tests-docs
  content: 'Phase 1: add event-loop tests (plan_review.rs), update channel_plan.rs, docs and changelog; run fmt, clippy, tests and file-size check'
  status: pending
- id: p1-ship
  content: 'Phase 1: ship through the merge queue'
  status: pending
- id: p2-bar
  content: 'Phase 2: draw the review bar in the coordinator chat dock with Open, Edit, Proceed and Cancel buttons and mouse hits'
  status: pending
- id: p2-edit
  content: 'Phase 2: open the plan text in the plan view and edit it in the input, with Enter to proceed and Esc to stop'
  status: pending
- id: p2-typed
  content: 'Phase 2: add typed proceed and /build CODE in the coordinator chat, the bare /plan hint, and slash menu and help text'
  status: pending
- id: p2-tests-docs
  content: 'Phase 2: add UI and desktop pointer tests and docs decisions; run fmt, clippy, tests and file-size check'
  status: pending
- id: p2-ship
  content: 'Phase 2: ship through the merge queue and report to COO2'
  status: pending
---

# /plan: review a plan before work starts

Make `/plan <request>` in a coordinator's chat go through the coordinator's `assign` as usual, but with the member stopping after its plan. The plan then waits in the coordinator chat until the user proceeds (as written or edited) or cancels. Plain messages keep planning and building with no stop. The work ships in two phases: first the harness and coordinator side, then the chat UI.

## Todos

- [ ] Phase 1: add PlanReviewView, PlanReviewAnswer, PlanDecision, plan_request helpers, ChannelCommand::PlanReviews and UiEvent::ReviewPlan in aura-ui
- [ ] Phase 1: add task_cancelled_line and apply it in aura-exec-tools todo reports, with tests
- [ ] Phase 1: add Stage::Reviewing, review mark, AwaitReview, approve and saved-flow support in factory/flow and saved.rs, with tests
- [ ] Phase 1: add Build::AfterReview, plan_build, plan-ready note, FACTORY_RULES and COORDINATOR_RULES text
- [ ] Phase 1: add plan_only to assign (schema, /plan-turn enforcement, brief note) and route withdraw of a reviewing member to CancelReview
- [ ] Phase 1: add factory/review module (plan_ready, proceed, cancel, sync_ui), hooks, run.rs sync, places.rs, stalls skip and state_word
- [ ] Phase 1: route PlanInChannel text to the coordinator as /plan, update the UI notice and preview key, store reviews in the terminal App
- [ ] Phase 1: add event-loop tests (plan_review.rs), update channel_plan.rs, docs and changelog; run fmt, clippy, tests and file-size check
- [ ] Phase 1: ship through the merge queue
- [ ] Phase 2: draw the review bar in the coordinator chat dock with Open, Edit, Proceed and Cancel buttons and mouse hits
- [ ] Phase 2: open the plan text in the plan view and edit it in the input, with Enter to proceed and Esc to stop
- [ ] Phase 2: add typed proceed and /build CODE in the coordinator chat, the bare /plan hint, and slash menu and help text
- [ ] Phase 2: add UI and desktop pointer tests and docs decisions; run fmt, clippy, tests and file-size check
- [ ] Phase 2: ship through the merge queue and report to COO2

<!-- end of generated header: edit below -->

## How it works today

When the user types `/plan <text>` in a channel's chat, the input (`aura-ui-terminal` `keys/chat.rs::submit_input`, then `slash/modes.rs::request_channel_plan`) sends `UiEvent::PlanInChannel`. The hub then calls `channels/plan.rs::start_planner`, which adds an `engineer` member, opens its chat over the channel's, and hands it the text as a task. The coordinator never sees the request. That member, like every member, runs the software factory flow in `factory/flow.rs`: Assigned, then Planning (plan mode), then Building, then Shipping. When a planning turn writes a plan with `create_plan`, `advance` returns `Next::Build` and `factory/hooks.rs` queues the build at once. The report to the coordinator (`inbox/answers.rs`) waits for the build. A plain message goes to the coordinator, which hands out work with `assign` (`inbox/assignments.rs`), and the member plans and builds in the same way, with no stop.

The pieces to build on already exist. Flow stages are saved across restarts (`factory/saved.rs`). The plan dialog can parse a plan from its text (`PlanDoc::parse`). A queued message can be edited in the input (`queue_panel/edit.rs`). Typed phrases like "implement" and "go ahead" already mean "build it" (`plan_mode::is_build_phrase`, `slash/modes.rs::wants_build`). Member results already show in the coordinator's chat as channel posts (`channels/surface/post.rs`).

## Phase 1: plan-only work and approval in the harness

**Routing `/plan` to the coordinator.** `UiEvent::PlanInChannel` with a non-empty text now delivers `"/plan <text>"` to the coordinator as the user's message, with its attachments (`deliver_with_attachments`, `SteerSource::User`). The chat shows it when the turn starts. No planner is started. An empty text keeps today's `start_planner`, so `/mode plan` still behaves as it does now. A shared helper in `aura-ui/src/events/views/plans.rs` (`plan_request(text)` and `is_plan_request(text)`) keeps the `/plan ` prefix the same in the hub and the UI. The UI's `request_channel_plan` gets two small changes: its notice now reads "Sent to the coordinator: the plan comes back here for your review", and it keys queued attachment previews by `plan_request(text)` so pasted images still show.

**Plan-only in `assign`.**
- `AssignArgs` gains `plan_only: bool`, and the `assign` schema in `subagents/task_tool.rs` describes it.
- In `assign_now`, work is plan-only when `plan_only` is set or when the caller's current turn started from a `/plan` message (`factory_flows.prompt_of(caller)` passes `is_plan_request`). This holds even if the model forgets the flag.
- Before the letter is sent, the hub marks the member with `factory_flows.request_review(member)`. The brief gets a short line: plan only, the user reviews it before anything is built.
- `assign_now` is close to the 50-line limit, so this goes in a small helper.

**The flow.** `factory/flow.rs` gets a new stage, `Stage::Reviewing`, and a per-agent review mark (`Requested` or `Approved`). The mark carries a `ReviewedPlan`: path, rendered plan text, channel id, coordinator and subject. These live in a new child module, `factory/flow/review.rs`, so `flow.rs` stays under 500 lines.
- When a planning turn writes a plan while its review is `Requested`, `advance` (pure; it takes the mark as an argument) returns `Stage::Reviewing` and `Next::AwaitReview(path)`. Like `Build`, that defers the answer.
- `Approved` and no mark both keep today's `Next::Build`. So plain work is unchanged, and a unit test pins that down.
- A turn that starts at `Reviewing` goes back to `Planning` (`Planning::GoesOn`). This is how a change request revises the plan, and the new plan goes back to review.
- `build_unplanned` also accepts `Reviewing`. A user typing "implement" in the member's own chat is an explicit go.
- `Flows::approve(agent, edited)`: unedited moves the agent to `Building` with its plan path. Edited moves it to `Planning` with the mark set to `Approved`.
- `leave` and `forget_extras` drop the mark.
- A generation counter goes up on every review change, so the UI is updated only when something changed.
- `FlowRecord` and `SavedFlow` keep the stage and the review: `SavedStage::Reviewing`, plus `review` with serde defaults. The plan text counts against the existing `MAX_PROMPT_BYTES` budget. On restore, a reviewing member stays in plan mode and gets no work queued.

**Applying it in the event loop.** A new module `factory/review/mod.rs` (tests in `review/tests.rs`) holds the event-loop side, so `hooks.rs` (464 lines) only gains small calls.
- `plan_ready` runs on `Next::AwaitReview` from `after_local_turn` and `after_cloud_turn`. It reads the plan the turn wrote: `turn::written_plan`, extended to also read `overview` and the `plan` body, then `PlanFile::render`. It finds the member's channel and coordinator (`inbox::member_channel` on a blocking thread) and stores the `ReviewedPlan`. It queues a harness post under the member's name: "Plan ready for your review: <name>. Proceed, edit or cancel it above the input." A revised plan says "Revised plan ready…".
- The member stays in plan mode. Its chat note comes from a new `plan_mode::Build::AfterReview` (`agent_events/sink.rs::plan_ready_note`): "It waits for the user's review in the channel."
- `proceed(state, answer)` checks that the member is at `Reviewing` in that coordinator's channel. Unedited, it submits the same build work as `Next::Build`. For a local member that is `Work::Build`. For a cloud member, the hub leaves plan mode, says `BUILDING_PLAN`, starts the plan's progress, and sends the build prompt with the plan's todos. This is a shared helper taken out of `after_cloud_turn`. Edited, it submits an inbox prompt (`Request::Resume`): rewrite the plan at `<path>` with `create_plan` to match the edited version below (todos too), change nothing else, then end the turn. That turn writes the plan with the mark at `Approved`, so the normal `Next::Build` follows.
- `cancel(state, coordinator, member)` refuses while the member's turn runs (it is revising). Otherwise it ends the flow and leaves plan mode (`hooks::give_up_flow`), then posts "Plan cancelled; nothing was built." It removes what the member owes the coordinator and sends the coordinator a reply saying the user cancelled before any work started, with a new `<task_cancelled todo_id="…"/>` line for its todo. Last, it archives the member through the `archive` path `manage_members` uses (`agents/coordinated.rs`, made `pub(crate)`). Nothing is left behind: no member, flow stage, owed report or open todo.
- `sync_ui(state)` runs after each loop event in `run.rs`, next to the inbox save, and checks the generation counter. For each channel whose reviews changed it sends `UiCommand::Channel(ChannelCommand::PlanReviews { channel_id, reviews })`, with one `PlanReviewView` per member: member hex, code, subject, path, plan name, plan text, `revising`, and time. Restoring after a restart bumps the counter, so the UI gets the list again.

**New UI types** (in `aura-ui`, phase 1 so the hub compiles against them):
- `PlanReviewView`, `PlanReviewAnswer { coordinator, member, decision }` and `PlanDecision::{Proceed { edited: Option<String> }, Cancel }` go in `views/plans.rs`.
- `ChannelCommand::PlanReviews` goes in `channel_command.rs`.
- `UiEvent::ReviewPlan(PlanReviewAnswer)` goes in `event.rs`. That file is at 500 lines, so the outdated `PlanInChannel` doc is rewritten shorter to make room.
- `ui_events/mod.rs::domain_of` routes `ReviewPlan` to `Places`, and `places.rs` calls `review::proceed` or `review::cancel`.
- `aura-ui-terminal` stores the reviews per channel (a new arm in `commands/channels.rs`) so the exhaustive match compiles. Drawing them is phase 2.

**Todo cancel line.** `aura-exec-tools/src/todo/reports.rs` gets `task_cancelled_line(id)`, and `apply_reports` sets that todo to `Cancelled`. A list rebuilt from the conversation then ends the same way, with tests in `reports/tests.rs`. The reply that carries it lives in a new `inbox/cancelled.rs`, so `answers.rs` (433 lines) only makes `reply` and `Outcome` `pub(super)`.

**Withdraw by the coordinator.** In `assign`, `withdraw` on a member at `Reviewing` asks the loop to cancel its review. It uses the desk, the same way `cancel_start_if_idle` does: a new app-only `MemberAction::CancelReview`, with `skip_deserializing` and no change to `NAMES`, that runs `review::cancel`. This is how the user declines in words.

**Keeping a waiting member alone.**
- `stalls.rs::sweep` skips members at `Reviewing`, which wait on the user and not on themselves.
- `channels/prompt.rs::state_word` reports "plan waits for the user's review" in `<members_now>`.

**Prompts.**
- `plan_mode.rs` gets `Build::AfterReview`. Its text: the plan goes to the user for review and is built only once they approve it, possibly with edits. Ask only when a wrong guess is harmful. Write the plan, summarize it and end the turn, without implementing. `AgentHub::plan_build` returns it while the review is `Requested`. `power_stop.rs` and `agents/kernel.rs` handle the new variant.
- `FACTORY_RULES` gains one sentence: a task marked plan-only stops after the plan for the user's review.
- `COORDINATOR_RULES` gains a rule. A message starting with `/plan` asks for a plan the user reviews: hand it out at once with `assign` (`plan_only`), without asking first. Only the user starts the build. Pass the user's change requests to the member with `assign` `to`, and decline with `assign` `withdraw`. When the user approves in words, point them to Proceed.
- The existing "Never wait for an approval…" sentence stays as written (a test pins it) and gets "except a `/plan` plan the user reviews".

**Docs and tests.**
- `docs/software-factory.md` (monorepo `docs/`) gets a "Plan review with /plan" section with the flow, the new stage and the restart row. `repos/aura-harness/docs/cli.md` gets its `/plan`-in-a-channel paragraph rewritten. The changelog entry goes in `repos/aura-harness/changelog.d/`.
- Unit tests: `advance` and `Flows` with and without review (plain work still builds right away), saved-flow round trip, `is_plan_request` parsing, `render(Build::AfterReview)`, and the cancelled report line.
- Event-loop tests in `tests/plan_review.rs`, using the fixture's scripted "write a plan first" model:
  - `PlanInChannel` text reaches the coordinator as `/plan …` and starts no planner.
  - `assign` in a `/plan` turn marks plan-only.
  - A plan-only member's plan stops at `Reviewing`, with no build queued, no report to the coordinator, and a `PlanReviews` command sent.
  - Proceed unedited builds.
  - Proceed edited rewrites the plan, then builds.
  - Cancel archives the member and sends the cancelled reply.
  - A plain assignment still builds with no stop.
- `tests/channel_plan.rs` is updated: a `/plan` with text no longer starts a planner, while bare `/plan` and `/mode plan` still do.

## Phase 2: the chat UI

All of this is in `aura-ui-terminal`, which the desktop draws.
- **Review bar.** A new `app/review_bar.rs` and `renderer/review_bar/mod.rs` sit in the coordinator chat's dock, right above the plan bar, laid out and band-recorded the way `renderer/plan_bar` is so the desktop's taller rows line up. For each pending review of the channel on screen, newest first, at most three plus a "+N more" line:
  - Row one: "Plan for review · RUS478 · <plan name> — proceed?", or "RUS478 is revising its plan…".
  - Row two: the buttons `Open plan`, `Edit`, `Proceed`, `Cancel`. Proceed, Edit and Cancel are dimmed and inert while revising. The bar records the buttons' hit areas for the mouse (`mouse.rs`, `pointer_look.rs`).
- **Open plan** shows the reviewed plan's text with `PlanDoc::parse` in the existing plan view over the chat (a new `open_plan_text` next to `open_plan_doc`).
- **Edit** puts the plan in the input, the same way `start_queue_edit` does with a queued message: `take_draft`, kept in a new `review_edit` state. The text is the plan as a person reads it: `# name`, the overview, a `## Todos` list, then the body. The input's edit banner reads "Editing RUS478's plan: Enter proceeds with your edits · Esc stops editing". Enter sends `ReviewPlan` `Proceed`, with `edited` set only when the text changed. Esc puts the draft back. Asking for changes needs no new UI: the user writes to the coordinator, which passes the request on.
- **Proceed** sends `ReviewPlan` `Proceed` with no edits. **Cancel** asks first with the app's existing confirm dialog: "Cancel RUS478's plan? Nothing is built and the member is archived."
- **Typed approval.** In a coordinator chat with pending reviews, `/build [CODE]` or a typed proceed phrase (the `wants_build` list, shared) proceeds when exactly one review waits or CODE names one. Otherwise a notice asks which one.
- **Discoverability.** A bare `/plan` in a coordinator chat puts `/plan ` in the input with the hint "Type what to plan: its plan comes back here for your review before anything is built". The slash menu's `plan` entry and `help_text.rs` describe the channel meaning.
- **Plain messages.** `/plan <text>` in a coordinator chat keeps sending `PlanInChannel`. Plain messages are untouched, and a test proves they still go out as `UserMessage`.
- **Tests:**
  - Reviews show only in their channel's coordinator chat.
  - Edit, Enter and Esc work as described: edited text versus unchanged.
  - The buttons send the right events.
  - Typed proceed with one review proceeds, and with two it warns.
  - Bare `/plan` gives the hint.
  - The renderer draws the bar's rows.
  - A desktop pointer test lines up the bar's columns, as `plan_bar_columns.rs` does.
- **Docs.** The UX decisions go in `docs/software-factory.md` and `cli.md`, plus a changelog entry.

## Decisions

- **Only the user proceeds.** The coordinator can revise or cancel a reviewed plan but has no way to start its build. The kernel's plan mode holds the member until the Proceed button, a typed proceed, `/build`, or "implement" typed in the member's own chat. This is the safe reading of "until the user says go".
- **`/plan` is enforced by the hub.** An `assign` in a turn that started from `/plan` is plan-only whatever the model passes. Later turns rely on the rule. The coordinator is told to hand out a `/plan` request without asking questions first, so the review is where choices get settled.
- **Editing happens in the chat input**, like editing a queued message. This avoids building a new editor panel. Change requests in words go through the coordinator.
- **An edited plan is rewritten by its member**, which then builds it, so the plan file, its todos and the progress row stay the member's own.
- **The review shows as a bar above the input** rather than a card in the timeline. It stays visible and actionable without scrolling, and it stays out of the chat timeline that RUS476 is changing. A channel post marks the moment in the timeline.
- **Cancel archives the member and cancels the coordinator's todo** with a report line, not by trusting the model.
- **Bare `/plan` in a channel now hints instead of starting a planner.** `/mode plan` keeps opening one.

## What could go wrong

- `event.rs` and `command.rs` in `aura-ui` sit at the 500-line limit. New variants go into existing nested enums or replace doc lines, and `check_file_size.sh` runs before each ship.
- RUS472 is working in the chat input and RUS476 in the chat view. Phase 2 keeps its input changes to `submit_input`'s early branch and the edit banner. If the queue warns, pull and rebase.
- A member that answers an edit request with a question instead of a plan falls back to today's rule for questions. That is acceptable.
