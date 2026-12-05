---
name: 'Swarm view: list and graph modes'
overview: 'Add a List | Graph toggle to the top of the channel''s SWARM tab. List keeps today''s live tree. Graph is a new view: each machine (this computer, each cloud machine, the queue runner) is a box holding slots, each slot showing the agent in it and its state, with wires from the machines of coordinators and leads to the machines of the members they run. The choice is saved across restarts in the existing saved-selection file.'
created_at: 2026-12-05T20:13:43Z
author: 1cb1790368bd7548b6395e489404d2a57a9515d66010f52f15cf4bb9a2f5fe6c
model: claude/claude-opus-5-5
machine: aura-rus471-1cb1
todos:
- id: plumb
  content: Add machine and runs_on to PlacementState; fill them in aura-app cloud/view.rs; fix literals; App::placement_state_of
  status: pending
- id: model
  content: 'app/swarm/graph/model.rs: SwarmGraph, Machine, Slot, SlotState mapping, runner source, edges'
  status: pending
- id: layout
  content: 'app/swarm/graph/layout.rs: BFS layers, box sizing, lanes and wire polylines, content size'
  status: pending
- id: toggle
  content: SwarmView enum, SwarmState view and graph state, strip clicks and hover, set_swarm_view
  status: pending
- id: persist
  content: LastSelection.swarm_view, restore and last_selection, desktop share across tabs
  status: pending
- id: pointer
  content: Graph wheel and shift-wheel pan, drag pan, slot click and hover; mouse.rs hooks
  status: pending
- id: render
  content: 'renderer/swarm strip.rs and graph.rs: strip, wires with junction glyphs, machine frames, slots'
  status: pending
- id: tests
  content: Model, layout, app, renderer, persistence and desktop tests; existing SWARM tests green
  status: pending
- id: docs
  content: design-system.md decisions, module docs, changelog entry
  status: pending
- id: ship
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship
  status: pending
---

# Swarm view: list and graph modes

Add a List | Graph toggle to the top of the channel's SWARM tab. List keeps today's live tree. Graph is a new view: each machine (this computer, each cloud machine, the queue runner) is a box holding slots, each slot showing the agent in it and its state, with wires from the machines of coordinators and leads to the machines of the members they run. The choice is saved across restarts in the existing saved-selection file.

## Todos

- [ ] Add machine and runs_on to PlacementState; fill them in aura-app cloud/view.rs; fix literals; App::placement_state_of
- [ ] app/swarm/graph/model.rs: SwarmGraph, Machine, Slot, SlotState mapping, runner source, edges
- [ ] app/swarm/graph/layout.rs: BFS layers, box sizing, lanes and wire polylines, content size
- [ ] SwarmView enum, SwarmState view and graph state, strip clicks and hover, set_swarm_view
- [ ] LastSelection.swarm_view, restore and last_selection, desktop share across tabs
- [ ] Graph wheel and shift-wheel pan, drag pan, slot click and hover; mouse.rs hooks
- [ ] renderer/swarm strip.rs and graph.rs: strip, wires with junction glyphs, machine frames, slots
- [ ] Model, layout, app, renderer, persistence and desktop tests; existing SWARM tests green
- [ ] design-system.md decisions, module docs, changelog entry
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How SWARM works today

SWARM is a channel-only chat tab (`ChatTab::Swarm`). `App::refresh_swarm` (`aura-ui-terminal/src/app/swarm/mod.rs`) rebuilds a pure `SwarmTree` (`app/swarm/tree.rs`) every time the tab is drawn, from the open channel's members, their live state and the merge queue. It is drawn as shared list rows by `renderer/swarm/mod.rs`, so a terminal and the desktop look the same. The tree already knows each node's role (coordinator, lead, member, subagent), its parent, and its `NodeState` (Failed, Held, Starting, Waiting, Working, Done, Idle).

What the UI knows about machines today:

- `App`'s placement map (`app/host_tab/mod.rs`, `CloudUi::placements`) holds a `PlacementState` for every placed agent and every agent spawned on a placed agent's machine. The app sends these from `aura-app/src/event_loop/cloud/publish.rs` (`marked_agents`). An agent missing from the map runs on this computer.
- `PlacementState` (`aura-ui/src/host.rs`) has the placement (local or cloud), the machine's state and whether it is asleep. It does **not** have the machine's name, or which placed agent's machine a spawned agent runs on. The app already works both out in `event_loop/cloud/view.rs`: `placed_for` gives the root agent, and `fleet().view(..)` gives a `MachineView` whose `machine.name` is the machine.
- The queue runner is a programmed instance. `App::programmed_instance_in(ProgrammedAgent::MergeRunner, channel_id)` gives its code (`MRU1`), its `InstanceState` (running, idle, stuck, stopped) and its `InstancePlace` (local, or a cloud machine name). The channel's `MergeQueueView` gives the running and queued entries.

So the only missing data is the machine name and the root agent. These get added to `PlacementState` instead of being guessed.

## Phase 1: send machine identity to the UI

Add two optional fields to `PlacementState`, both `#[serde(default, skip_serializing_if = "Option::is_none")]`, so old payloads still read:

- `machine: Option<String>`: the cloud machine's name (`aura-rus471-815c`), when the fleet knows it. Empty names are dropped.
- `runs_on: Option<String>`: the hex id of the placed agent whose machine this agent runs on, set only when that is another agent (a subagent spawned there).

In `event_loop/cloud/view.rs`, `placement_state` keeps the original agent id before calling `placed_for`. It sets `runs_on` when the root differs and `machine` from `MachineView.machine.name`. `saved_state` sets `runs_on` from `saved.root` when it differs from the agent, and leaves `machine` as `None` because nothing is known while the hub is down. Every struct literal of `PlacementState` that lists all its fields gets `..PlacementState::default()`: the production one in `app/host_tab/switch.rs` and the tests the compiler finds. Add `App::placement_state_of(agent_id) -> Option<&PlacementState>` beside `placement_of`.

Test: a unit test in `event_loop/cloud/saved_tests.rs` checks that a saved child's state names its root in `runs_on`, and that the root's state has none.

## Phase 2: the graph model and layout (pure)

Add `app/swarm/graph/` to `aura-ui-terminal`. It is pure like `tree.rs`: no `App`, tested on its own.

`model.rs` builds a `SwarmGraph` from `GraphSources`: the `SwarmTree`, a `place_of(&str) -> Place` closure, and an optional `RunnerSource` (the runner instance's code, state and place, the running entry's id, branch and agent label, and the queued count).

- `Place` is `Local` or `Cloud { root, machine, status }`. The App turns the placement map into this. An agent missing from the map is local; a cloud agent's `root` is `runs_on`, else its own id.
- A `Machine` has a `kind` (`Local`, `Cloud`, `Runner`), a stable `key` (`local`, `cloud:<root hex>`, `runner:<machine>`), a `name` and an optional `status`. The name is `this computer` for the local machine. For a cloud machine it is the first slot's machine name, else `cloud · <root code>`. The status is the machine state: `ready`, `asleep`, `starting`.
- A `Slot` has the node index (for a member), its code and who, a `SlotState`, its `depth` inside the machine (nested under a parent on the same machine), and `parent_code` when its parent runs on another machine.
- Machines are ordered by first appearance in tree order. The local machine is always first, even with no one on it. The runner comes after the members' machines. Slots keep tree order.
- `edges: Vec<(usize, usize)>` holds one edge from a parent's machine to a child's machine whenever the two differ, deduplicated.
- The runner gets its own `Runner` machine when its place is a cloud machine. When it runs locally, its slot goes on `this computer`. With no runner instance, there is no runner slot.
- A machine with no slots gets one `Empty` slot.

`SlotState` is Working, Starting, Held, Failed, Idle or Empty, each with a `word()`. It maps like this:

| Source | Slot state |
|---|---|
| `NodeState::Working` | Working |
| `NodeState::Starting`, `NodeState::Waiting` | Starting |
| `NodeState::Held` | Held |
| `NodeState::Failed` | Failed |
| `NodeState::Done`, `NodeState::Idle` | Idle |
| `InstanceState::Running` / `Idle` / `Stuck` / `Stopped` | Working / Idle / Failed / Empty |

`layout.rs` computes a `GraphLayout` from the graph and the panel width.

- **Layers:** machines are layered by a breadth-first walk over the machine edges. Roots are the machines with no incoming edge; if every machine is in a cycle, the first one is the root. Machines the walk does not reach start a new walk at layer 0. The runner goes in layer 0, after the roots. Within each layer after the first, machines are sorted by their leftmost parent's position, then by tree order.
- **Boxes:** each box is the same width. That width is the panel width shared across the widest layer, clamped between `MIN_BOX_W` (24) and `MAX_BOX_W` (40), with `GAP_X` (3) between boxes. A box is `2 + 2 * slots` rows tall, because each slot takes two rows. Layers are centred across the widest one.
- **Wires:** only edges from layer L to layer L+1 are drawn. With a shortest-path layering, those are the only forward edges. Each parent with edges gets its own lane row in the gap below its layer, so the gap is `1 + lanes + 1` rows. A wire is a right-angled polyline. It goes down from the parent's bottom-border centre to its lane, across to the child's centre column, and down to the row above the child's top border. Same-layer and back edges are not drawn; the child's slot shows `← CODE` (its `parent_code`) instead.
- **Size:** the layout records each box's canvas rectangle, each slot's two-row rectangle and the content size, for panning and hit-testing.

## Phase 3: the toggle, persistence and pointer

`app/swarm/view.rs` adds `SwarmView { List, Graph }` (serde snake_case, default List, `label()` returning `List` and `Graph`). It is re-exported from the crate root. `SwarmState` gains `view`, the graph state and the strip's drawn chips.

The graph state lives in `app/swarm/graph/mod.rs`: the graph, the layout, a `canvas::viewport::Viewport` used at zoom 1 and never hosted, and the slot rectangles drawn last frame.

App methods:

- `swarm_view()` returns the current view, and `set_swarm_view(view)` changes it and asks for a redraw.
- A click on a strip chip switches the view. `HoverTarget::SwarmView(SwarmView)` lights the chip under the pointer.
- `refresh_swarm` also rebuilds the graph and layout when the view is Graph. The data is the same live data the list uses, so the graph follows members as they start, move or finish.
- **In Graph mode, the wheel pans the view.** Up and down pan vertically. Shift with the wheel, or a tilting wheel, pans sideways, as `scroll_flow` does. `scroll_up`/`scroll_down` pan too. A press on empty canvas starts a drag (`Viewport::start_drag`/`drag_to`/`end_drag`), wired into `drag_left` and the release path in `mouse.rs`. The wheel's SWARM branch in `mouse.rs` becomes a single call into the swarm module, so `mouse.rs` stays under 500 lines.
- A click on a member's slot opens its chat (`open_swarm_agent`), as a list row does. A click on the runner's slot opens the runner panel (`open_runner_panel_of`). `HoverTarget::SwarmSlot(usize)` lights the slot under the pointer.

Persistence uses the existing saved-selection file, `LastSelection` (`ui_selection.json`), which already keeps the user's CHANNELS order and groups:

- Add `swarm_view: SwarmView` with `#[serde(default)]`, so older files still read and give List.
- `restore_selection` sets the view from the saved selection.
- `last_selection` includes the view in both of its branches, so a change made before a restored selection is brought back still counts.
- `take_selection_change` and the CLI and desktop savers then save it as it changes, with no further work.
- On the desktop, `Tabs::share_channel_layout` (`aura-desktop/src/router/selection.rs`) also gives the front tab's view to the other tabs.

## Phase 4: drawing

`renderer/swarm/mod.rs` splits the body into a one-row strip and the content below it.

- `renderer/swarm/strip.rs` draws `List` and `Graph` with the shared tabs component (`draw_tabs`, `TabFit::Padded`), as REPO's filter strip does: the picked one lit, the hovered one shaded. It records the chips and hands the row to the desktop with `flat_band` and a one-row `PaneView`, copying `repo_tab/strip.rs`.
- In List mode, the rows draw below the strip exactly as now.
- `renderer/swarm/graph.rs` draws the Graph mode into the grid, so the terminal and the desktop show the same thing. The desktop already paints rounded box characters as shapes. Nothing is hosted, and no list `PaneView` is given for this area.
  - It clamps the pan to the content, sets the viewport's view, and offsets every canvas cell by the area minus the pan, clipping to the area.
  - Wires go first. Each cell collects up, down, left and right bits from every wire through it. The bits map to light box characters, so crossings and tees join cleanly (`┼`, `├`, `┬`). A wire starts with `┬` on the parent's border and ends with `▼`, in `theme.colors.muted`.
  - Each machine is a rounded frame in `theme.colors.faint`. Its title sits on the top border: the placement mark (`PlacementView::mark`; the runner uses the cloud mark), the name and the muted status, for example `╭─ 💻 this computer ──╮` or `╭─ ☁ aura-rus3-1a2b · asleep ─╮`.
  - Each slot's first row has the status icon (the spinner from `working_icon` while working or starting, otherwise a `StatusDot`), the code and who, indented by depth, with the state word right-aligned in its color: warning for held, `failure_color` for failed, muted for idle and empty.
  - Each slot's second row is the list's second row (`node::second_row`), followed by `← CODE` when the parent is elsewhere. For the runner, it reads `q17 · aura/footer · RUS3` or `N queued`. Text is cut with `…` to the box.
  - It records each visible slot's screen rectangle for the pointer.
- When the graph overflows the panel, a muted `drag or scroll to pan` hint appears at the right end of the strip.

## Tests

- **Model** (`app/swarm/graph/tests/model.rs`, table-driven):
  - Members are grouped by placement: local; a cloud member with its subagent on the same machine; two cloud members on two machines.
  - A cloud runner gets its own machine, and a local runner's slot sits on this computer.
  - Every row of the state table maps as listed.
  - An empty local machine gets an Empty slot.
  - `parent_code` is set across machines and not within one.
  - Edges are deduplicated.
- **Layout** (`tests/layout.rs`):
  - The coordinator's machine is in the top layer and its members' machines in the next.
  - Boxes in a layer never overlap, and box height follows the slot count.
  - Every drawn wire starts on its parent's bottom border and ends right above its child.
  - Two parents get separate lanes.
  - A back edge draws no wire.
  - A narrow panel clamps box width to `MIN_BOX_W`, and the content size covers every box.
  - The junction-glyph mapping gets a small table test.
- **App** (`app/swarm/tests.rs`, or a new `app/swarm/graph/tests/app.rs` if that file would pass 500 lines):
  - Clicking `Graph` on the strip switches the view, and clicking `List` switches it back.
  - The view survives `last_selection` then `restore_selection`, and a `LastSelection` without the field parses to List.
  - In Graph mode, the wheel and Shift with the wheel pan the viewport and clamp at the edges.
  - Clicking a member's slot opens its chat.
  - A new channel list with a member now working changes that slot's state on the next draw.
- **Renderer** (`renderer/tests/swarm_graph.rs`):
  - In a terminal, Graph shows `this computer`, a cloud machine's name, each slot's code and state word, and a wire character between layers.
  - The strip shows `List` and `Graph` in both views.
  - With host panels, Graph gives only the strip's pane view and no hosted canvas.
- **Existing tests:** the SWARM list tests keep passing with the strip above the rows.
- **Desktop** (`shell/snapshot/swarm.rs`): a click through the window on `Graph` switches the view, and the screen shows `this computer`.
- **Persistence** (`last_selection/tests.rs`): a round-trip check covers the new field.

## Decisions

These go in `docs/design-system.md`, under the SWARM bullets, and in the PR description.

- The toggle is a strip at the top of SWARM's body, drawn with the shared tabs component like REPO's filters, not in the panel's header bar. The desktop draws that bar itself, so a body strip looks the same in both front ends.
- Graph is drawn on the shared cell grid in rounded box characters, not on a hosted canvas. The terminal and the desktop match, and the GRAPH canvas stays untouched. It pans at zoom 1 with no zoom.
- A slot is an agent placed on a machine: the placed member, plus any subagents it spawned there. No machine capacity exists in the data, so Empty appears only for a machine that holds no one, such as an idle this computer or a stopped runner.
- Waiting (a turn waiting for its machine, or a reconnect) is shown as Starting. Done is shown as Idle, and its task keeps its `✓`. Archived members are left out, because their machines are gone. The supervisor is left out, because it watches the app, not the swarm.
- Placement is shown by grouping into machine boxes. Who runs whom is shown by wires between machines. A relationship a wire can't show (same layer or backwards) is shown as `← CODE` on the slot.
- The choice is saved in `ui_selection.json` next to CHANNELS' order and groups, and shared across desktop tabs.

## Shipping

Work on the current branch `aura/swarm-view-list-and-graph-modes-rus471`, which is clean on `origin/main`. Add `repos/aura-harness/changelog.d/swarm-view-list-and-graph-modes-rus471.md`.

Before `git_ship`, run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop`
- `bash scripts/check_file_size.sh`

New files stay under 500 lines and functions under 50.
