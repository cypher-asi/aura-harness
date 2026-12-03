---
name: 'Left panel: drop the stacked section headings'
overview: Remove the accordion of section headings that still draws inside the left (agents) panel's body under every tab, so each tab shows only its own list under the unchanged top tab bar (CHANNELS, PROJECTS, AGENTS, WORKFLOWS as text tabs, then ARCHIVE, INTEGRATIONS and BENCH as icon tabs).
created_at: 2026-12-03T07:05:29Z
author: bd85ab031cda274a9af20be3b6fd4f9943212ea282a4d521f9b52231f960e42d
model: claude/claude-opus-5-5
machine: aura-rus278-bd85
todos:
- id: start
  content: git_start_task for the left panel sections removal
  status: pending
- id: renderer
  content: render_agents_panel passes the whole inner body to the open tab; delete renderer/agents/sections.rs
  status: pending
- id: app-state
  content: Remove SECTIONS, section_index, section_count, agent_sections, set_section_headings, agent_section_at and dead len() helpers
  status: pending
- id: new-tests
  content: 'Add renderer/tests/agents_tabs_only.rs: no foreign headings per tab, tab strip four text tabs then three icons'
  status: pending
- id: fix-tests
  content: Update tests that relied on section headings (roster, integrations, hosted_icons, context menu, archive, bench, desktop panel_rest)
  status: pending
- id: desktop-test
  content: 'Desktop test: painted CHANNELS panel has no other tab''s heading'
  status: pending
- id: docs
  content: Update STYLEGUIDE.md and add changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy, tests for aura-ui-terminal and aura-desktop, file-size check
  status: pending
- id: ship
  content: git_ship
  status: pending
---

# Left panel: drop the stacked section headings

Remove the accordion of section headings that still draws inside the left (agents) panel's body under every tab, so each tab shows only its own list under the unchanged top tab bar (CHANNELS, PROJECTS, AGENTS, WORKFLOWS as text tabs, then ARCHIVE, INTEGRATIONS and BENCH as icon tabs).

## Todos

- [ ] git_start_task for the left panel sections removal
- [ ] render_agents_panel passes the whole inner body to the open tab; delete renderer/agents/sections.rs
- [ ] Remove SECTIONS, section_index, section_count, agent_sections, set_section_headings, agent_section_at and dead len() helpers
- [ ] Add renderer/tests/agents_tabs_only.rs: no foreign headings per tab, tab strip four text tabs then three icons
- [ ] Update tests that relied on section headings (roster, integrations, hosted_icons, context menu, archive, bench, desktop panel_rest)
- [ ] Desktop test: painted CHANNELS panel has no other tab's heading
- [ ] Update STYLEGUIDE.md and add changelog.d entry
- [ ] fmt, clippy, tests for aura-ui-terminal and aura-desktop, file-size check
- [ ] git_ship

<!-- end of generated header: edit below -->

## What causes it

RUS237's restructure (commit `f4804915b`, "Left panel: tabs become sections under a HOME title") replaced the agents panel's tab bar with an accordion. `crates/ui/aura-ui-terminal/src/renderer/agents/sections.rs` lays out one heading per list in `AgentsTab::SECTIONS`. Headings above the open one stack at the top, the open list goes in the middle and the headings after it are pinned to the bottom of the panel. `render_agents_panel` in `renderer/agents/mod.rs` calls `sections::layout` and `sections::render_headings` before it draws the open tab's list into the leftover `body`.

RUS256 (`ce61d82a6`) put the top tab bar back, but on purpose "over the kept sections": a tab and a section heading both opened the same list. So both still draw. On CHANNELS, which is first in `SECTIONS`, every other heading ends up pinned under "+ New channel", as the screenshot shows. On other tabs the earlier headings sit above the list as well. The desktop paints the terminal grid, so the same renderer causes the bug there. The fix belongs in that one renderer and the app state that backs it, not in any single tab.

## The change

The header bar is not changed: `agents_header`, `AgentsTab::LABELLED`, `ICON_TABS`, `layout` and the desktop `TabStrip` stay as they are. RUS277's shared header, collapsible-heading and tab components are not touched either. This change only touches the agents panel's section logic in `aura-ui-terminal`.

- In `renderer/agents/mod.rs`, `render_agents_panel` passes the whole `inner` area from `render_body_block` to the open tab's renderer as its body. The module docs drop the parts about sections and heading clicks.
- Delete `renderer/agents/sections.rs` and its `mod sections;` line. Its unit tests go with it. The other foldable headings inside lists (channel groups, info, archive days) use `ListHeading` directly and do not change.
- In `app/apps/mod.rs`, remove `set_section_headings` and `agent_section_at`. `agent_tab_at` then only resolves the icon cells and the labelled tabs, and the docs on `on_agent_tabs`, `agent_tab_at` and `act_agents` stop mentioning headings.
- In `app/panel_areas.rs`, remove the `agent_sections` field.
- In `app/apps/agents_tab.rs`, remove `SECTIONS` and `section_index`, and change the module doc. `ALL` (Alt+digit order) stays.
- Delete `app/apps/sections.rs` (`section_count`) and its `mod sections;` line. Also delete `IntegrationsState::len` and `WorkflowsState::len` if nothing else uses them, so no dead-code warning is left.
- Update `STYLEGUIDE.md`: the paragraph after the bar diagram (around line 485) and the hosted-chevron note (around line 1332) say the panel body shows only the shown tab's list.
- Add a changelog entry at `repos/aura-harness/changelog.d/left-panel-only-top-tabs-no-stacked-sect-rus278.md`.

## Tests

Replace `renderer/tests/section_headings.rs` with `renderer/tests/agents_tabs_only.rs`, and update the `mod` line in `renderer/tests/mod.rs`. It covers:

- **Every tab draws only its own content.** For each tab in `AgentsTab::ALL`, open it with `select_pane_tab(PaneTab::Agents(tab))` and settle the swipes. Render at 140x40 and take the agents panel's rows under the bar row (the one with `🔧`). No row has a heading for any other tab: no `▸  LABEL` or `▾  LABEL` for any label, its own included. Where the tab has one, its own content marker shows, for example "New channel", "New project", "New agent", "New bench" or "No archived agents.".
- **The top tab strip stays the same on every tab.** The bar row holds CHANNELS, PROJECTS, AGENTS and WORKFLOWS (long or short labels) in that order, followed by `📦`, `🔌` and `🔧` in that order.
- **Clicking each tab opens it and the body starts at the panel's top.** For each tab, the first body row is that tab's content, not a heading. Keep `alt_digits_keep_their_numbers`.
- **On the desktop,** add a test in `chrome/tests/agents_bar.rs` or `shell/snapshot/panel_rest.rs` that the painted CHANNELS panel shows no other tab's label under the bar.

These existing tests depended on the headings and need updating:

- `app/tests/roster.rs`: remove `headings_on` and `test_clicking_a_section_heading_opens_it`. In the hover test, the hover on a heading row becomes a check that nothing is hovered there.
- `renderer/tests/roster.rs`: the default-layout checks for `▾  PROJECTS` and `▸  AGENTS`. "+ New project" and "+ New agent" become the panel's last row, just above the bottom border. The `▾` count no longer includes a PROJECTS heading.
- `renderer/tests/integrations_panel.rs`: `integrations_app` clicks the plug, not a heading. The heading test becomes a check that the plug opens the list with no heading.
- `renderer/tests/hosted_icons.rs`: `the_section_headings_chevrons_are_hosted_in_place` becomes a fixture that has a foldable list heading, such as a project fold or a channel group, or it is removed. The info test's count comment drops "the open section heading".
- `renderer/tests/bench_icon.rs`, `renderer/tests/channels.rs`, `app/apps/archive/tests/mod.rs`, `app/apps/bench/list/tests.rs`, `app/context_menu/tests/menus.rs` and `support.rs`: `second_cell_of` goes back to `cell_of` where the only other `▾` was the PROJECTS heading.
- Desktop `shell/snapshot/panel_rest.rs` `heading_counts_show_in_the_window_as_in_the_terminal`: drop the CHANNELS section-heading count assertion and keep the group heading and the parity check. Also check the `screens.rs` comment.

The build agent finds any remaining failures by running the suite, then fixes each by asserting the new layout and never by drawing headings again.

## Checks before shipping

Run these from `repos/aura-harness`: `cargo fmt --all`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, then `bash scripts/check_file_size.sh`. Then call `git_ship`. If RUS277's components land on main first, pull main and adapt where they touch `renderer/agents/mod.rs` or the header.
