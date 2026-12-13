---
name: Live plan card in agent chat
overview: The chat's plan card ticks its steps off from the plan's real progress, live, and the cloud plan row's N/M actually moves when a member writes its plan and builds it in the same turn. The desktop card is restyled to the app's plan/todo look.
created_at: 2026-12-13T02:57:55Z
author: 1c046c2b8138cb05a671ae84ed4d6ce1e061e421e00d8a6dbb46278c74513f3e
model: claude/claude-opus-5-5
machine: aura-rus913-1c04
todos:
- id: hub-start
  content: 'aura-app: start cloud plan progress from a create_plan call seen mid-turn; tests'
  status: pending
- id: card-follow
  content: 'aura-ui-widgets: PlanCard::follow and saved_plan_path; tests'
  status: pending
- id: chat-wiring
  content: 'aura-ui-terminal: ChatLineCache follows live plans, revision + layout + doc; tests'
  status: pending
- id: desktop-style
  content: 'aura-desktop: card on chat background, list text styles; tests'
  status: pending
- id: ship
  content: changelog, fmt, clippy, tests, git_ship
  status: pending
---

# Live plan card in agent chat

The chat's plan card ticks its steps off from the plan's real progress, live, and the cloud plan row's N/M actually moves when a member writes its plan and builds it in the same turn. The desktop card is restyled to the app's plan/todo look.

## Todos

- [ ] aura-app: start cloud plan progress from a create_plan call seen mid-turn; tests
- [ ] aura-ui-widgets: PlanCard::follow and saved_plan_path; tests
- [ ] aura-ui-terminal: ChatLineCache follows live plans, revision + layout + doc; tests
- [ ] aura-desktop: card on chat background, list text styles; tests
- [ ] changelog, fmt, clippy, tests, git_ship

<!-- end of generated header: edit below -->

## What is wrong

- **The card never moves.** `PlanCard::of` (aura-ui-widgets) reads its to-dos' statuses from the `create_plan` call's arguments only, so they stay as written (all unchecked). Nothing feeds the plan's progress (`PlanView`, from `UiCommand::SetPlan`/`SetPlans`/`UpsertPlan`) into the chat's line cache, and the cache's block revision only hashes message versions, so even a changed status would never redraw the card.
- **The pinned row stays at 0/N for a cloud member.** The hub keeps a cloud member's plan progress (`factory::plan_row::PlanProgress`) only from `start_progress`, which runs when a *planning turn ends* with `Next::Build`. A cloud member that writes its plan and goes straight on building in the same turn (what the screenshot shows: no "Plan written: building it now." line) moves to `Building` through `build_unplanned`, but the progress is never started, so `todos_updated` finds no plan (or a stale one from the previous task) and sends nothing. The row the user sees is the machine's plan file with the stage laid on, which nothing on the machine updates: 0/5 until the end.

## Changes

### Hub (aura-app)
- `PlanProgress` also follows the `create_plan` calls of a cloud turn (`ToolStart`/`ToolInput`/`ToolResult`, from `WaitingMark::see`). When one succeeds while the member is in the factory flow, the plan it wrote (parsed from the call's input with the same reader `turn::written_plan` uses, factored out) becomes the plan the row tracks, replacing any earlier task's, and the row is sent at once.
- Unit tests: a create_plan call seen mid-turn starts the progress, a later todo list moves it to N/M, a failed call or one outside the flow does nothing.

### Card follows progress (aura-ui-widgets, aura-ui-terminal)
- `PlanCard::follow(&[TodoView])` gives each to-do the state of its step in the live plan (by position when the counts match, else by content), plus `saved_plan_path(step)`.
- `ChatLineCache` keeps the live steps of the plans the app knows (the active plan first, then the TASKS plans), rebuilt only when their fingerprint changes. A plan card's block hashes the steps of its plan into its revision, and both the terminal rows and the desktop doc (`BlockSource`) draw the card with them, so the card redraws when a step moves and only then.
- Tests: the card follows; the cache re-lays a plan card out when its plan's progress changes and its doc element carries the new states.

### Desktop look (aura-desktop)
- The card sits on the chat's own background (no lighter `surface` fill), with its border in the app's rule color, as the pinned plan row and the to-do drawer do; the hover fill stays the button hover.
- Its label, title and overview use the list's text style and size (the grid's font size, a cell tall a line), as TASKS and the plan row set them: label and overview in the list's second tier, title bold in the first. The one-off 0.85x/1.2x scales go. To-dos keep the shared TASKS row and `TaskMark` marks, which now show done/in progress.

## Decisions
- The terminal (TUI) card keeps its existing box; the restyle is the desktop card the user reported.
- Matching card to-dos to plan steps goes by position when counts match, since plans never add or drop to-dos; otherwise by content.
