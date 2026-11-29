---
name: Archive icon and WORKFLOWS tab
overview: Turn the agents panel's ARCHIVE tab into an icon cell, alongside INTEGRATIONS' plug and BENCH's wrench, in both the terminal and aura-desktop. Add a WORKFLOWS app tab that lists workflows in two-line rows, with create, rename, duplicate, delete (confirmed), enable/disable and run now, built against a small local API until RUS201's core lands.
todos:
- id: icons-list
  content: Turn the header's icon_tab/lead_icon pair into an icon list (terminal header, areas, PaneChrome)
  status: pending
- id: archive-icon
  content: Make ARCHIVE an icon tab (📦, tooltip, order, Alt-digit, Left/Right) and add the WORKFLOWS tab entry
  status: pending
- id: desktop
  content: 'Desktop: icon list in layout/quads/hits/tooltip and the archive_box glyph'
  status: pending
- id: events
  content: 'aura-ui: WorkflowView, WorkflowAction, SetWorkflows, UiEvent::Workflow'
  status: pending
- id: app-side
  content: 'aura-app: WorkflowsApi trait, MemoryWorkflows, action handler sending the list back'
  status: pending
- id: panel
  content: 'Terminal WORKFLOWS app: two-line rows, keys, prompts, delete confirmation, wheel, open in main area'
  status: pending
- id: canvas-seam
  content: Placeholder workflow_canvas renderer as the seam for FEN6
  status: pending
- id: tests
  content: Write the icon, panel, action, confirmation, wheel, desktop and aura-app tests
  status: pending
- id: docs
  content: Update STYLEGUIDE.md, the help screen and add the changelog fragment
  status: pending
- id: checks
  content: Run fmt, clippy, tests and the file-size check for the changed crates
  status: pending
- id: ship
  content: Pull main, ship through the queue (or push and PR), report PR and merge commits
  status: pending
---

# Archive icon and WORKFLOWS tab

Turn the agents panel's ARCHIVE tab into an icon cell, alongside INTEGRATIONS' plug and BENCH's wrench, in both the terminal and aura-desktop. Add a WORKFLOWS app tab that lists workflows in two-line rows, with create, rename, duplicate, delete (confirmed), enable/disable and run now, built against a small local API until RUS201's core lands.

## Todos

- [ ] Turn the header's icon_tab/lead_icon pair into an icon list (terminal header, areas, PaneChrome)
- [ ] Make ARCHIVE an icon tab (📦, tooltip, order, Alt-digit, Left/Right) and add the WORKFLOWS tab entry
- [ ] Desktop: icon list in layout/quads/hits/tooltip and the archive_box glyph
- [ ] aura-ui: WorkflowView, WorkflowAction, SetWorkflows, UiEvent::Workflow
- [ ] aura-app: WorkflowsApi trait, MemoryWorkflows, action handler sending the list back
- [ ] Terminal WORKFLOWS app: two-line rows, keys, prompts, delete confirmation, wheel, open in main area
- [ ] Placeholder workflow_canvas renderer as the seam for FEN6
- [ ] Write the icon, panel, action, confirmation, wheel, desktop and aura-app tests
- [ ] Update STYLEGUIDE.md, the help screen and add the changelog fragment
- [ ] Run fmt, clippy, tests and the file-size check for the changed crates
- [ ] Pull main, ship through the queue (or push and PR), report PR and merge commits

<!-- end of generated header: edit below -->

## How the panel works today

The agents panel's header (`renderer/agents/mod.rs`) draws four labelled tabs, CHANNELS, PROJECTS, AGENTS and ARCHIVE, then two icon cells at the right end: INTEGRATIONS' `🔌` (the "lead" icon) and BENCH's `🔧`. The two icon cells are hard-wired as a pair all the way through:
- **Terminal header:** `PanelHeader { lead_icon, icon_tab }` and `BarEnd { lead, icon }` in `renderer/header`.
- **Click areas:** `agent_lead_icon` and `agent_icon_tab` in `panel_areas.rs`.
- **Desktop data:** `PaneChrome { lead_icon_tab, icon_tab }` in `app/panes.rs`.
- **Desktop chrome:** `BarLayout { lead_icon_tab, icon_tab }` in `aura-desktop/src/chrome`. `glyphs.rs` draws each icon as quads: `wrench` and `plug`.

`AgentsTab` (`app/apps/agents_tab.rs`) holds the order for Alt+digit (`ALL`), the labelled tabs (`LABELLED`), each icon tab's glyph and tooltip, and the Left/Right order (`shifted`).

Every list goes through `WheelViews`, and `app/tests/wheel_every_list.rs` doesn't build until a new list is in it. The Integrations app (`app/apps/integrations.rs`, `renderer/agents/integrations.rs`) is the newest app tab and the model for this one. Its list comes from the session as a `UiCommand`; actions go back as a `UiEvent`; input-line prompts use an `AppState`; and `aura-app` answers off the event loop. A benchmark takes over the main area through `App::bench_draws_center()` in `chat_panel::render_other_tab`.

## Part 1: ARCHIVE as an icon

The fixed pair becomes a short list. This is the only way to get a third icon without a third copy of every field.
- **Terminal:** `PanelHeader::icon_tabs: Vec<IconTab<T>>` replaces `icon_tab` and `lead_icon`, and `bar_end` takes a list of icon widths. The panels that set both to `None` (chat, records, sandbox) set an empty list. HOST keeps its single computer icon.
- **Desktop data:** `PaneChrome::icon_tabs: Vec<PaneTab>`, ordered left to right.
- **Click areas:** `PanelAreas::agent_icons: Vec<(Rect, AgentsTab)>`, so a click or hover maps to its tab.
- **Desktop chrome:** `BarLayout::icon_tabs: Vec<(Rectangle, PaneTab)>`. Layout, quads, hit-testing and tooltips iterate it.

The new order, left to right:

```text
│ CHANNELS │ PROJECTS │ AGENTS │ WORKFLOWS │ 📦 │ 🔌 │ 🔧 │
```

- **Terminal glyph:** `📦`. It is two columns wide like `🔧` and `🔌`, and it has emoji presentation by default, so no terminal draws it one column wide. Tooltip "Archive".
- **Desktop glyph:** a new `glyphs::archive_box`: a lidded archive box (a lid wider than the body, the body under it, and a handle slot in the body's middle). It's laid out from the box's edges with the same parity rules as `wrench` and `plug`.
- **Keys:** Alt+digits keep their numbers. `ALL` becomes Channels 1, Projects 2, Agents 3, Bench 4, Archive 5, Integrations 6, Workflows 7. Workflows is appended so no existing digit changes. Left/Right follow what is drawn: CHANNELS, PROJECTS, AGENTS, WORKFLOWS, Archive, Integrations, Bench, then wrap.
- **States:** the active state, hover shade and tooltip come from the shared icon-cell code, so Archive gets them as BENCH and INTEGRATIONS do.

## Part 2: the WORKFLOWS tab

**The local interface.** It mirrors what I sent RUS201, and is switched to RUS201's API when its core merges:
- **The view:** `aura-ui` gets `events/views/workflows.rs` with `WorkflowView`. It holds `id`, `name`, `enabled` and `running`; `ignition: WorkflowIgnition` (`Schedule | Webhook | Event`) with an `ignition_label`; `next_run_at: Option<DateTime<Utc>>`; `last_run: Option<WorkflowRun { status: Ok | Failed | Cancelled, at }>`; and `nodes: usize`. It also gets `WorkflowAction`, one of `Refresh | Create { name } | Rename { name } | Duplicate | Delete | SetEnabled(bool) | RunNow`.
- **Messages:** a new `UiCommand::SetWorkflows(Vec<WorkflowView>)` and a new `UiEvent::Workflow { id, action }`.
- **App side:** `aura-app/src/workflows/` defines a `WorkflowsApi` trait (list, create, rename, duplicate, delete, set_enabled, run_now). Its implementation for now is in memory, `MemoryWorkflows`. Each action runs off the event loop and sends the list back, as `integrations::act` does. Until RUS201's core lands, workflows last only for the session, and "run now" answers with a notice that workflows can't run yet. Switching to RUS201's API is one constructor in `workflows::open`.

**The list.** Each workflow is two rows, as in MEMBERS:
- Row 1 is a `list_row` holding the shared `StatusDot`: `Busy` while running, `Ok` when enabled, `Off` when disabled, `Failed` when enabled and its last run failed. Then the name, a muted badge with the ignition kind and label (`schedule · every 1h`), and the next run time at the right end (`next 14:00`, or `—`).
- Row 2 is a `detail_row`: the last run's status and when, through the shared `relative_time` (`last run ok · 5m ago`, or `never run`), then `· 7 nodes`.
- A "+ New workflow" row is pinned to the bottom, as other lists do.

Rows are built only for the visible window (`skip(first).take(visible)` before any line is made), so the cost doesn't grow with the number of workflows.

**Actions.** Each is a key and a right-click menu entry:
- `n` or the pinned row: create. It asks for a name on the input line.
- `r`: rename, also asking on the input line.
- `c`: duplicate.
- `x`: delete. The input line asks `Delete "<name>"? y/N`, and only `y` + Enter sends `Delete`.
- `e`: enable or disable.
- `g`: run now.
- Enter or a click: open the workflow in the main area.

The input-line prompts reuse the Integrations pattern, with a new `AppState::WorkflowInput`.

**The hand-off to FEN6.** `App::open_workflow(id)` makes `workflow_draws_center()` true. `chat_panel::render_other_tab` then calls `renderer::workflow_canvas::render_workflow`. For now that is a placeholder showing the name, ignition, node count and "Canvas: coming". FEN6 replaces its body; I've sent FEN6 the signature.

The wheel gets `WheelList::Workflows`, and the wheel test covers it.

## Docs and changelog

`crates/ui/aura-ui-terminal/STYLEGUIDE.md` gets the bar's new order and the archive icon in its icon-tab paragraph and its desktop paragraph, plus a WORKFLOWS section describing the two rows. The help screen's `Alt+↑/↓/1..5` becomes `1..7`, with a line for WORKFLOWS' keys. The changelog fragment is `changelog.d/workflows-tab-rus205.md`.

## Tests

- **Terminal header:** the archive icon sits left of 🔌 and 🔧; clicking it opens ARCHIVE; while ARCHIVE is open its cell shows the active state; hovering shows "Archive"; Alt+5 still opens Archive; Left/Right order.
- **Desktop chrome:** three icon boxes in order, a hit test on the archive box, its tooltip, and the archive glyph's quads staying inside its box.
- **WORKFLOWS:**
  - Rows render with both lines: dot, name, ignition, next run; then last run via `relative_time`, and the node count.
  - Each key sends its `UiEvent::Workflow` action.
  - Delete sends nothing until `y`, and Esc or `n` cancels.
  - Enter opens the workflow in the main area.
- **The wheel:** turning it over WORKFLOWS leaves the selection unchanged (in `wheel_every_list` and a focused test).
- **aura-app:** `MemoryWorkflows` round-trips create, rename, duplicate, delete, enable and run now, and the action handler sends `SetWorkflows`.

## What could go wrong

- **Overlaps with other agents.** The header refactor touches files FEN6, RUS206 and RUS200 may also be changing. I've messaged them, RUS201 and RUS204, and will pull main before shipping.
- **RUS201's types.** If they differ, only the aura-app adapter and `WorkflowView`'s fields change; the panel stays.
- **No push tools.** If the ship tools are off on this machine, I'll push what I can and report it.
