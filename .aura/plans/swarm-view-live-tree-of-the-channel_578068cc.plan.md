---
name: 'Swarm view: live tree of the channel'
overview: 'Replace the SWARM tab''s four-level canvas (archived, active, runner, main) with an expandable list tree of the open channel: channel, coordinator, leads and members, subagents, each row showing its task, factory stage and plan progress, working state, placement and where its branch is in the merge queue. Clicking a row opens that agent''s chat; archived and finished members start folded.'
created_at: 2026-12-05T04:35:49Z
author: 6309cc4ab2c45d6683f2c2d7741f81063f0473f0db3e43e51c5044a7cac1c713
model: claude/claude-opus-5-5
machine: aura-rus449-6309
todos:
- id: types
  content: 'aura-ui: FactoryStage, MemberFactoryView and AgentSummary::factory with serde test'
  status: pending
- id: hub
  content: 'aura-app: channels/member_stages.rs fills factory on the channels list, with unit test'
  status: pending
- id: model
  content: 'aura-ui-terminal: app/swarm tree.rs, merge.rs, rows.rs and tests; drop model/layout/slots/motion/open'
  status: pending
- id: glue
  content: SwarmState folds/scroll/rows, pointer.rs hover/click/wheel, redraw due; remove DetailView::Swarm and Front::Swarm
  status: pending
- id: render
  content: renderer/swarm list tree with depth-generic guides, renderer tests
  status: pending
- id: desktop
  content: 'aura-desktop: remove canvas/swarm.rs and TabCanvas::Swarm, rewrite snapshot/swarm.rs'
  status: pending
- id: docs
  content: design-system.md Swarm entry and decisions, changelog fragment
  status: pending
- id: ship
  content: fmt, clippy, tests, file size check, git_ship, report to COO2
  status: pending
---

# Swarm view: live tree of the channel

Replace the SWARM tab's four-level canvas (archived, active, runner, main) with an expandable list tree of the open channel: channel, coordinator, leads and members, subagents, each row showing its task, factory stage and plan progress, working state, placement and where its branch is in the merge queue. Clicking a row opens that agent's chat; archived and finished members start folded.

## Todos

- [ ] aura-ui: FactoryStage, MemberFactoryView and AgentSummary::factory with serde test
- [ ] aura-app: channels/member_stages.rs fills factory on the channels list, with unit test
- [ ] aura-ui-terminal: app/swarm tree.rs, merge.rs, rows.rs and tests; drop model/layout/slots/motion/open
- [ ] SwarmState folds/scroll/rows, pointer.rs hover/click/wheel, redraw due; remove DetailView::Swarm and Front::Swarm
- [ ] renderer/swarm list tree with depth-generic guides, renderer tests
- [ ] aura-desktop: remove canvas/swarm.rs and TabCanvas::Swarm, rewrite snapshot/swarm.rs
- [ ] design-system.md Swarm entry and decisions, changelog fragment
- [ ] fmt, clippy, tests, file size check, git_ship, report to COO2

<!-- end of generated header: edit below -->

## How the swarm view works today

The SWARM tab (`ChatTab::Swarm`, channels only) was built by RUS379 before leads and the factory stages existed. `App::refresh_swarm` rebuilds `SwarmModel` each time the tab is drawn from `open_channel()` (members, archived members), `open_channel_queue()` and `task_list.tasks()`. `app/swarm/model.rs` sorts it into four levels (ARCHIVED, ACTIVE, RUNNER, MAIN); `layout.rs` places boxes on the shared canvas, `slots.rs` puts tasks and merges in them, `motion.rs` glides slots between boxes, and `open.rs` turns a click into `DetailView::Swarm` (`renderer/detail/swarm.rs`). The desktop paints it in `aura-desktop` `canvas/swarm.rs` through `TabCanvas::Swarm`; a terminal gets `renderer/swarm.rs`'s text fallback.

It only shows depth-0 members, so leads' members and every subagent are missing, it has no factory stage or plan progress, and a click opens a detail view instead of the agent's chat.

## What the app already holds

- **Members list:** `ChannelSummary::members` is depth-first (`nest_members`): coordinator first, then its members at depth 0, each followed by what it started at depth+1. A lead is a member whose `definition` is `lead` (`LEAD_DEFINITION`); leads have no `task` tool, so a lead's children are members and any other member's children are subagents. `archived_members` are flat. Each `AgentSummary` carries `running`, `error`, `starting`, `start_step`, `waiting`, `reconnecting`, `waiting_for_sign_in`, `held_on_plan_limit`, `plan_mode`, `task` (assignment, `done`), and placement comes from `App::cloud_owner`.
- **Todo drawer and member card:** `App::hud_of(id)` keeps every member's todos and queued messages live, on screen or not (`Hud::todo_progress`, `Hud::queued`). The member hover card already reads these.
- **Channel tasks:** `task_list` holds plans and tasks, but off-screen `SetPlan` commands are dropped (`shows_active_agent_only`), so a member's factory stage never reaches the UI. Only the hub knows it: `factory_flows.stage_of(agent)` and, for cloud members, `factory_flows.progress` (what `channel_tasks` reports to the coordinator).
- **Merge queue:** `MergeQueueView::entries` (queued, running, merged, failed, superseded, `parked`), `live_of(id)` with `progress_at(now)` for step and percent and `place` in line, and `agent_link_target(label)` maps an entry's agent label to an id.

## Step 1: the factory stage reaches the UI

In `aura-ui` `events/views/agents.rs` add `FactoryStage` (`Assigned`, `Planning`, `Building`, `Shipping`, serde snake_case, with `label()`) and `MemberFactoryView { stage, progress: Option<(usize, usize)> }`, and `AgentSummary::factory: Option<MemberFactoryView>` (`serde(default, skip_serializing_if)`). Re-export them from `events`.

In `aura-app` add `event_loop/channels/member_stages.rs`, called from `summaries_with` in `channels/list.rs` right after `member_tasks::fill`. It fills each listed member's `factory` from `hub.factory_flows.stage_of(agent)` and, when the cloud plan the hub follows is the one `plan_of` names, its `plan.progress()`, the same rule `coordinator_view::member_stages` uses. A pure `apply` takes the stages as a map so it is unit-tested like `member_tasks`. The channels list is re-sent with every paced agent list, so the stage follows turn starts and ends.

## Step 2: the tree model (pure, no App)

Replace `app/swarm/{model,layout,slots,motion,open}.rs` and their test folders with:

- `app/swarm/tree.rs`: `SwarmTree::build(&TreeSources)`. Sources are the channel, the queue, `now` in Unix seconds, `agent_of` (label to id) and `live: &dyn Fn(&AgentSummary) -> AgentLive` (`working` from `App::agent_thinking`, `cloud` from `cloud_owner`, `queued` and `todos` from `hud_of`). It walks `members` with a depth stack and makes a `SwarmNode` per non-system member: `id`, `role` (Coordinator, Lead, Member, Subagent), `level`, `parent`, `children`, `code`, `who` (`channel_member_label`), `task` (`member_card::shown_title`), `stage`, `progress`, `cloud`, `state`, `queued`, `merge` and `finished`. Archived members become `NodeState::Archived` nodes in their own list.
- `app/swarm/merge.rs`: `merge_badge(entries, live, now, id, agent_of)` picks the agent's most relevant entry: running beats queued beats the newest finished one, and superseded is ignored. It returns `MergeBadge::{Testing { step, percent }, Queued { place }, Parked, Landed, Failed}`.
- `app/swarm/rows.rs`: `visible_rows(&tree, &SwarmFolds) -> Vec<SwarmRow>` flattens it as `Channel`, then `Node(i)` depth-first with each parent's active children first, then a `Finished { parent, count }` fold row and, if opened, its finished children, then `ArchivedHeading { count }` and, if opened, `Archived(i)`.

State, stage and progress rules:

| Field | Rule |
|---|---|
| state | `error` gives Failed; held on sign-in or plan limit gives Held; `starting` or `start_step` gives Starting; `waiting` or `reconnecting` gives Waiting; working gives Working; `task.done` gives Done; otherwise Idle |
| stage | `factory.stage`, else Planning while `plan_mode` |
| progress | live HUD todos when the member has any (what its card shows), else `factory.progress` |
| finished | Done, with no working, failed or held node under it |

## Step 3: SwarmState and App glue

`app/swarm/mod.rs` keeps the open flag, `SwarmFolds` (folded node ids, opened finished groups, archived open), the first row shown, the rows area and the `SwarmRow` drawn on each screen row, and `time_due`. `App::swarm_tree()` builds the tree from the open channel each draw. Add `app/swarm/pointer.rs`:

- `HoverTarget::SwarmRow(usize)` lights a row.
- A click on a node's icon column (when it has children), on a Finished row or on the ARCHIVED heading folds or opens it.
- A click anywhere else on a node, or on the channel row, opens that agent's chat with `channel_member_index` and `open_channel_member`, the path MEMBERS uses. The coordinator and the channel row go back to the channel's chat, and an archived member opens its archived chat.
- The wheel over SWARM scrolls rows (`mouse.rs`, `scroll.rs`). `smooth.rs` keeps excluding SWARM from pixel chat scrolling.
- `redraw.rs` `timed_steps` takes `take_swarm_due()`: while a node shows a merge under test, the tab is drawn again every 2 s so its percent moves.

Remove what no longer applies: `DetailView::Swarm` and `renderer/detail/swarm.rs`, `Front::Swarm` in `hosted_canvas.rs` (it becomes the flow's alone), `swarm_canvas`, `swarm_animating`, `click_swarm_at`, the swarm `take_marks` and `set_view` calls in `renderer/mod.rs`, and the `pub use app::swarm` re-export in `lib.rs`.

## Step 4: rendering with the shared list components

Rewrite `renderer/swarm.rs` (split into `renderer/swarm/` if it passes 500 lines) to draw `ListView` rows through `Body::items(app, (area, inner), 2)` and `Body::draw_rows` with `PaneTab::Chat(ChatTab::Swarm)`, so the desktop paints them as native list rows with no canvas. Each node is a two-row `ListItem`, as in MEMBERS:

- **First row:** tree guides from a depth-generic version of `spawn_guides_below` (refactored in `renderer/agents/projects.rs` to take a depth lookup; MEMBERS' output unchanged), then the icon, then `who`, with the code at the right end (`RowEnd::Code`) and the cloud (`agent_cloud`/`cloud_mark`). The icon is the spinner (`working_icon`) while working or starting, else the fold chevron for a node with children, else a status dot: `Failed` red, `Ok` for done, `Off` for archived, and `Waiting` otherwise.
- **Second row:** `Fix the parser · building 3/5 · testing build 42% · 2 queued`, joined by ` · ` and leaving out empty parts. A Failed, Held, Starting or Waiting node instead shows the MEMBERS status line from `channel_side::member_status` (made `pub(super)`), in its color: red for failed, warning for held.
- **Channel row:** `#slug` with the channel title, then `N working · M idle · K held` and the queue's `1 testing · 2 queued`, plus `main broken` or `queue held` in red when they apply.
- **Fold rows:** `ListRow::Heading(ListHeading::foldable(..))`, `ARCHIVED · 3` and `2 finished`, closed by default.

A terminal sees the same rows, so the old text fallback goes too.

## Step 5: desktop cleanup

Delete `aura-desktop/src/canvas/swarm.rs` and the `TabCanvas::Swarm` variant, the swarm branch of `shell/refresh.rs` `canvas_of`, and `front.swarm_animating()` in `shell/pacing.rs`. Update the doc comments in `canvas/pen.rs`, `shell/pointer/canvas.rs` and `snapshot/graph_pinned.rs` (its pinned hash stays). Rewrite `shell/snapshot/swarm.rs`: the window draws SWARM's rows from the pane view (no hosted canvas), the screen shows the lead's member and its subagent, and a click through the window on a member's row opens that member's chat.

## Tests

All tests use fixed fixtures and a fixed `now`.

- `app/swarm/tree/tests.rs`: nesting of a channel with coordinator, a lead with two members (one with a subagent), a plain member with a subagent, and system and archived members (roles, levels, parents); a missing coordinator; stage from `factory` and from `plan_mode`; HUD progress over factory progress; each state rule; finished detection.
- `app/swarm/merge/tests.rs`: table-driven, covering running with live stages (step and percent), queued with place, parked, landed, failed, superseded ignored, newest wins, and an unknown label giving nothing.
- `app/swarm/rows/tests.rs`: archived and finished hidden by default and shown when opened, and a folded node hides its subtree.
- `app/swarm/tests.rs`: the tab is still channel-only and cycles (kept); clicking a member row sends the switch and opens its chat; clicking the coordinator goes back to the channel's chat; the chevron folds; the wheel scrolls; leaving the channel closes SWARM; a new `SetChannels` shows at once (live).
- `renderer/tests/swarm_tab.rs`: the terminal rows in order with guides and second-row text (`building 2/5`, `testing build 40%`, `1 queued`, the held line in warning); the `ARCHIVED · 2` and `1 finished` rows; a `PaneView` for `PaneTab::Chat(ChatTab::Swarm)` when panels are hosted.
- `aura-app` `member_stages` unit test and the `aura-ui` serde round trip for `MemberFactoryView` (an old row without it still reads).

## Docs, changelog and checks

Replace the **Swarm view** entry and the SWARM decisions in `docs/design-system.md` with the tree, and add a changelog fragment at `repos/aura-harness/changelog.d/swarm-view-live-tree-of-the-new-structur-rus449.md` (Changed and Removed). Run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`, and `cargo test -p aura-app member_stages`
- `bash scripts/check_file_size.sh`

Then `git_ship`.

## Decisions

- **A list tree, not a canvas.** Expanding and collapsing, status dots, the spinner, guides and native desktop rows all exist for lists, so the tree looks like MEMBERS and PROJECTS in both front ends. The canvas, slot motion and swarm detail view are removed rather than adapted. The GRAPH canvas (`Viewport`, `CanvasPen`) stays.
- **Merge status lives on each member's row.** It replaces the RUNNER and MAIN levels. The channel row sums up the queue, and QUEUE remains the place for the queue itself.
- **Stage comes from the hub; progress comes from the HUD.** The factory stage is filled on the channels list (`AgentSummary::factory`), since the UI cannot know building from shipping. Progress prefers the member's live todos, as the member card does, so it moves between list refreshes.
- **What a click does.** It opens the agent's chat, as MEMBERS does; only the chevron and the fold rows fold. There is no hover card on SWARM rows: the second row already says what the card would. The member hover card and the channel list code are not touched; only `channel_side::member_status` becomes `pub(super)`, so RUS445's grouped channel agents card is unaffected.
- **What starts open.** Active nodes start expanded. Finished members (task done and nothing working under them) fold under a `N finished` row per coordinator or lead, and archived members under `ARCHIVED · N`, both closed by default.
- **Live updates stay cheap.** The tree is rebuilt only while SWARM is drawn, in O(members + queue entries), and only visible rows are laid out. A redraw is asked for only while a merge under test is on screen, every 2 s.
- **What is left out.** System members (merge runner, supervisor) stay in MEMBERS and QUEUE, not the tree. The channel's task list is no longer read: the assignment and todos replace it.
