---
name: 'SWARM tab: swarm canvas view'
overview: Add a channel-only SWARM tab to the chat panel. It shows archived agents, active agents, the merge runner and main as a bottom-to-top tree on a canvas shared with the GRAPH tab. Task and merge slots glide between levels using the shared `FoldMotion`, and clicking a slot or object opens it over the chat. It ships in four phases through the merge queue.
created_at: 2026-12-04T18:28:04Z
author: 815cbaf7b7daf5c9067987aff49ced803809e9b8d701955a1c0faf547e088cc8
model: claude/claude-opus-5-5
machine: aura-rus379-815c
todos:
- id: p1-golden
  content: 'Phase 1: pin a hash of the GRAPH desktop canvas quads before refactoring'
  status: pending
- id: p1-viewport
  content: 'Phase 1: extract canvas::viewport::Viewport and make FlowState hold it'
  status: pending
- id: p1-pen
  content: 'Phase 1: extract desktop canvas/pen.rs CanvasPen; graph Pen wraps it'
  status: pending
- id: p1-pointer
  content: 'Phase 1: generic App hosted_canvas/pan/zoom/click/hover; desktop pointer uses them'
  status: pending
- id: p1-ship
  content: 'Phase 1: doc, changelog, checks, git_ship, report when landed'
  status: pending
- id: p2-tab
  content: 'Phase 2: ChatTab::Swarm for channels only, open flag and tab plumbing'
  status: pending
- id: p2-layout
  content: 'Phase 2: swarm model and bottom-to-top layout with adjacent-level edges'
  status: pending
- id: p2-render
  content: 'Phase 2: renderer/swarm.rs hosted marks and terminal text fallback'
  status: pending
- id: p2-desktop
  content: 'Phase 2: desktop canvas/swarm.rs painter, refresh and paint wiring'
  status: pending
- id: p2-ship
  content: 'Phase 2: tests, doc, changelog, checks, ship, report when landed'
  status: pending
- id: p3-slots
  content: 'Phase 3: task and entry slots placed in agent, runner and main objects'
  status: pending
- id: p3-motion
  content: 'Phase 3: FoldMotion slot moves, handoff origin, swarm_animating in busy()'
  status: pending
- id: p3-ship
  content: 'Phase 3: movement tests, doc, changelog, checks, ship, report'
  status: pending
- id: p4-hit
  content: 'Phase 4: hit_at for slots and objects, click routing'
  status: pending
- id: p4-modal
  content: 'Phase 4: DetailView::Swarm view with FoldMotion open; reuse MergeEntry and MergeRunner'
  status: pending
- id: p4-ship
  content: 'Phase 4: modal tests, doc decisions, changelog, checks, ship, final report'
  status: pending
---

# SWARM tab: swarm canvas view

Add a channel-only SWARM tab to the chat panel. It shows archived agents, active agents, the merge runner and main as a bottom-to-top tree on a canvas shared with the GRAPH tab. Task and merge slots glide between levels using the shared `FoldMotion`, and clicking a slot or object opens it over the chat. It ships in four phases through the merge queue.

## Todos

- [ ] Phase 1: pin a hash of the GRAPH desktop canvas quads before refactoring
- [ ] Phase 1: extract canvas::viewport::Viewport and make FlowState hold it
- [ ] Phase 1: extract desktop canvas/pen.rs CanvasPen; graph Pen wraps it
- [ ] Phase 1: generic App hosted_canvas/pan/zoom/click/hover; desktop pointer uses them
- [ ] Phase 1: doc, changelog, checks, git_ship, report when landed
- [ ] Phase 2: ChatTab::Swarm for channels only, open flag and tab plumbing
- [ ] Phase 2: swarm model and bottom-to-top layout with adjacent-level edges
- [ ] Phase 2: renderer/swarm.rs hosted marks and terminal text fallback
- [ ] Phase 2: desktop canvas/swarm.rs painter, refresh and paint wiring
- [ ] Phase 2: tests, doc, changelog, checks, ship, report when landed
- [ ] Phase 3: task and entry slots placed in agent, runner and main objects
- [ ] Phase 3: FoldMotion slot moves, handoff origin, swarm_animating in busy()
- [ ] Phase 3: movement tests, doc, changelog, checks, ship, report
- [ ] Phase 4: hit_at for slots and objects, click routing
- [ ] Phase 4: DetailView::Swarm view with FoldMotion open; reuse MergeEntry and MergeRunner
- [ ] Phase 4: modal tests, doc decisions, changelog, checks, ship, final report

<!-- end of generated header: edit below -->

## How things work today

The GRAPH tab lives in `aura-ui-terminal`.

- `app/flow/` holds `FlowState`. It mixes the graph's data (lanes, nodes, folds, selection) with the canvas machinery: pan, zoom, the drawn `FlowView`, whether the front end hosts it, the clip of uncovered cells, the drag that pans, `pan_by`, `zoom_at` and `take_marks`.
- `renderer/flow/mod.rs` either draws the cards in box characters or blanks and marks the cells for the desktop.
- The desktop paints the hosted canvas in `aura-desktop/src/canvas/mod.rs` (`Canvas`, `Pen`, `clipped`, `fit`) and `canvas/card.rs`.
- Its pointer code (`shell/pointer/canvas.rs` and `shell/pointer/mod.rs`) talks to the GRAPH tab directly through `flow_canvas`, `flow_canvas_clip`, `pan_flow`, `zoom_flow`, `click_flow_at` and `hover_flow_at`.

Chat tabs are `ChatTab` in `app/chat_tabs/mod.rs`. A channel shows only `CHANNEL_CHAT_TABS = [Chat, Terminal]`.

All the data the swarm needs is already on `App` and kept live by existing events:

- `open_channel()` gives `members`, `archived_members` and `coordinator_id`.
- `open_channel_queue()` gives the `MergeQueueView`: entries with Queued, Running, Merged and Failed states, `merged` shas, `runner` and `live`.
- `task_list.tasks()` gives `TaskView`s, each with an `agent_id`.
- `agent_link_target(label)` maps an entry's agent label to an agent id.

No new event or source is needed.

The over-the-chat view is `DetailView` (`app/detail.rs`, `open_detail`/`close_detail`). It already has `MergeEntry` (`open_merge_entry`) and `MergeRunner` (`open_merge_runner`). The shared motion is RUS375's `aura_ui::design::FoldMotion`: 150 ms, cubic ease-out, with `starting`, `progress`, `between` and `running`.

## Phase 1: one canvas component, graph unchanged

On the app side, add `aura-ui-terminal/src/canvas/viewport.rs` with a `Viewport`. It holds the pan, the zoom (clamped to the existing `MIN_ZOOM`/`MAX_ZOOM`), the drawn area, `hosted`, the clip and the panning drag. Its operations are moved verbatim from `app/flow/view.rs`, `app/flow/mod.rs` and `renderer/flow/mod.rs`:

- `set_view`, `hosted_area`, `canvas_at(column, row)` and `clamp_pan(content)`;
- `pan_by`, `zoom_at` and `center_on`, each returning whether it moved, so the flow can set `detached` as it does now;
- the drag start, move and end;
- `mark_hosted(buffer)` and `take_marks(buffer)`.

`FlowState` keeps its graph-only parts (selection-following `sync_view`, `detached`, the minimap) and holds a `Viewport`. `FlowView` stays as a public alias so callers don't change.

`App` gains front-tab-agnostic entry points: `hosted_canvas()` (area, clip, pan, zoom), `pan_canvas`, `zoom_canvas`, `click_canvas_at` and `hover_canvas_at`. In phase 1 they only route to the flow. The old `*_flow` methods stay and delegate.

On the desktop side, add `aura-desktop/src/canvas/pen.rs` with a `CanvasPen`:

- canvas-to-pixel `x`/`y`, `shown` ranges and `line` width;
- `write` (with greeking below `GREEK_BELOW`), `fold_marker`, `run` and `rise`;
- a box `frame` lifted from `card_frame`, plus `fit`;
- `clip_into`, the clip loop of `Canvas::quads`, with `clipped`.

The graph's `Pen` wraps a `CanvasPen` and keeps names, wires and cards. `shell/pointer/canvas.rs` and the canvas drag in `pointer/mod.rs` switch to the generic `App` calls.

The proof that the graph is unchanged comes first. Before any refactor, add a desktop test that builds the GRAPH scene from the existing snapshot fixtures (`shell/snapshot/graph.rs`), hashes its canvas quads, and pins the hash recorded on current main. The existing flow, renderer and pointer canvas tests must pass untouched. Add `Viewport` unit tests: zoom keeps its anchor, pan rejects non-finite values, `canvas_at` works, and the moved `take_marks` cases still hold.

## Phase 2: the SWARM tab and its layout

Add `ChatTab::Swarm` (label `SWARM`, short `SWM`) to `CHANNEL_CHAT_TABS`, after TERMINAL, so existing tab positions don't move. Projects never show it: `refuses_chat_tab` already guards that. `chat_tab()`, `set_chat_tab`, `show_chat_tab` and `restore_chat_tab` learn the new open flag.

Add `aura-ui-terminal/src/app/swarm/`:

- `model.rs`: a pure `SwarmModel::build(channel, queue, tasks)` with no `App`. It produces the four levels: main, runners, active agents (members without `system` set) and archived agents (`archived_members`).
- `layout.rs`: places objects bottom to top, archived first, as canvas cell rectangles. Each level is centred across the widest level, with a fixed gap between levels for the edges. Edges join each object to its parent one level up.
- `mod.rs`: `SwarmState` with a `Viewport`, the open flag and the layout, rebuilt from the model whenever the tab renders. The tab is driven by the live data already arriving, with no new events.

Add `renderer/swarm.rs`. When the desktop hosts the canvas, it marks the cells for the front end. In a terminal it draws the static text fallback described under Decisions.

On the desktop, add `canvas/swarm.rs`, a `SwarmCanvas` painted with `CanvasPen`: object frames with title and subtitle, a level label, and right-angled edges in the theme's `faint`/`muted`/`primary`. Wire it into `paint/mod.rs` and `shell/refresh.rs` beside `canvas_of`. Pointer pan, zoom and drag reach it through the phase 1 generic calls.

Tests:

- Layout ordering: the main row is above the runner row, which is above the active and then the archived rows. Every edge joins adjacent levels.
- System members are left out, and the archived cap applies.
- SWARM shows only for an open channel, and Tab cycling covers it.
- The terminal fallback reads as described.
- A desktop snapshot shows the canvas hosted with its clip.

## Phase 3: slots and their movement

The model gains slots with a stable `SlotKey`:

- `Task(id)` for each open or running task, in its agent's object, running first.
- `Entry(id)` for each merge entry, wherever it currently is:
  - queued or running, on the runner, running first, then oldest queued;
  - merged, on main as a commit slot showing the merged sha and branch, newest first;
  - failed, back in its agent's object, since the work is returned to be fixed;
  - superseded entries are hidden.

Each object shows a fixed number of slot rows and a `+N more` row.

`app/swarm/motion.rs` diffs each new layout against the last one:

- A slot whose key changed objects starts a `FoldMotion` from its old place to its new one.
- A first-seen entry starts from the place of its agent's most recently departed task slot within a handoff window, otherwise from its agent's object.
- The first build after opening the tab animates nothing.
- `slot_place(key, now)` gives the eased position, and `animating(now)` says whether any slot is still moving. Every function takes `now`, so tests use fixed instants.

The desktop draws slots at `slot_place`. `Shell::busy` adds `front.swarm_animating()` so frames keep coming while slots move.

Tests:

- An entry's slot goes from agent to runner to main as its state goes Queued, then Running, then Merged.
- A failed entry returns to its agent.
- The task-to-entry handoff starts from the task's place.
- The eased position matches `FoldMotion::between` at the start, partway and at `FOLD`.
- Nothing moves on first open.

## Phase 4: click to open, in a view over the chat

Add `app/swarm/hit.rs`: `SwarmLayout::hit_at(x, y)` returns a slot, then an object, then nothing, at any pan and zoom. `click_canvas_at` routes it to `App::open_swarm_item`:

| Clicked | Opens |
|---|---|
| A queue entry or a commit | The existing `DetailView::MergeEntry` (`open_merge_entry`) |
| The runner | `DetailView::MergeRunner` |
| A task, an agent or main | A new `DetailView::Swarm(Box<SwarmDetail>)`, drawn by `renderer/detail/swarm.rs` with the existing info and document components |

The new view shows:

- for a task: title, state, agent, plan and todo, summary and items;
- for an agent: code, state, definition, its tasks and its merges;
- for main: target, repo and recent commits.

The open runs on `FoldMotion`: the panel's rows unfold over `FOLD`, and the desktop keeps frames coming while it does. Esc and the close button bring SWARM back as it was left.

Tests:

- Hit-testing a slot, an object and empty canvas, at zoom and pan.
- Each kind opens the right `DetailView` with the right id.
- Esc closes it and SWARM is front again.
- A desktop pointer test clicks a slot through the window.

## Decisions

These are recorded in `docs/design-system.md`, along with the new Canvas component (`Viewport` plus `CanvasPen`) and the Swarm view.

- **Terminal:** SWARM is shown in a terminal with a static text fallback rather than left out. This keeps the channel's tab row, its order and Tab cycling the same in both front ends. The fallback lists MAIN (recent commits), RUNNER (running and queued), ACTIVE (each agent and its task count) and ARCHIVED (a count), top-down, with no canvas and no clicks.
- **Edges:** every edge joins adjacent levels. An active agent goes to the runner that holds its entries (the first runner otherwise), and the runner goes to main. An archived agent goes to the channel's coordinator, which handed out and gathered its work.
- **Runners:** one runner object per channel queue. Several running entries share it. The layout takes a list, so more runners need no change to it.
- **Archived cap:** archived agents are slot-less objects, capped at the newest 12 plus a `+N archived` object.
- **Movement:** only slots that change objects animate. Objects reflow at once. Every animation uses `FoldMotion`.
- **Hit-testing:** clicks hit a slot's target place, not its in-flight place.
- **The modal:** the view over the chat is the existing `DetailView` path, with a new `Swarm` variant beside `MergeEntry` and `MergeRunner`. I asked RUS377 about its plan modal. If it lands a shared modal component before phase 4, phase 4 builds on that instead.
- **The swarm canvas component:** the canvas extracted from GRAPH is the shared component. The workflow editor's own `canvas::View` stays separate.

## Shipping and checks

Each phase ships with `git_ship` and lands before the next begins. Phase 1 goes on the current branch. Each later phase gets its own `git_start_task` branch off updated main. Each phase adds a changelog entry in `repos/aura-harness/changelog.d/<branch>.md`.

Run these from `repos/aura-harness` before each ship:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

New files stay under 500 lines and functions under 50.

I report to COO2 after each phase lands and at the end.
