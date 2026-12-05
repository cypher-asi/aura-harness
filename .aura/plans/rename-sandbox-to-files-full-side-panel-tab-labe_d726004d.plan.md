---
name: Rename SANDBOX to FILES, full side-panel tab labels
overview: 'Rename the side panel''s SANDBOX tab to FILES everywhere users see it. Make every tab in that bar show its full label at normal widths in the terminal UI and the desktop app: PROCESSES becomes an icon tab, and the right column opens at least 42 columns wide.'
created_at: 2026-12-04T18:20:07Z
author: da2cde6491f1870c057ce2532cdd7dfb49859a4522f5bd1ad6b6b76700e91fb3
model: claude/claude-opus-5-5
machine: aura-rus376-da2c
todos:
- id: start
  content: git_start_task for the rename and full tab labels
  status: pending
- id: icon
  content: Add Icon::Activity (Carbon activity) via gen_carbon_icons.mjs and icon/mod.rs
  status: pending
- id: side-tab
  content: Rename SidePanelTab::Sandbox to Files, FILES/FLS labels, Processes as lead icon tab
  status: pending
- id: render-pointer
  content: Draw the Processes lead icon in renderer/sandbox.rs and map its cell in side_tab_at
  status: pending
- id: columns
  content: Default right column to at least 42 columns in renderer/columns.rs
  status: pending
- id: strings
  content: Update slash menu text, empty messages and desktop const names
  status: pending
- id: tests
  content: Update terminal tests and add full-label, icon-click and column-width tests
  status: pending
- id: desktop-test
  content: 'Add desktop test: full side-bar labels at common window sizes, channel too'
  status: pending
- id: docs
  content: Update STYLEGUIDE (record the icon choice) and docs/*.md SANDBOX mentions
  status: pending
- id: changelog
  content: Write changelog.d fragment named after the branch
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests of aura-ui/aura-ui-terminal/aura-desktop, file size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Rename SANDBOX to FILES, full side-panel tab labels

Rename the side panel's SANDBOX tab to FILES everywhere users see it. Make every tab in that bar show its full label at normal widths in the terminal UI and the desktop app: PROCESSES becomes an icon tab, and the right column opens at least 42 columns wide.

## Todos

- [ ] git_start_task for the rename and full tab labels
- [ ] Add Icon::Activity (Carbon activity) via gen_carbon_icons.mjs and icon/mod.rs
- [ ] Rename SidePanelTab::Sandbox to Files, FILES/FLS labels, Processes as lead icon tab
- [ ] Draw the Processes lead icon in renderer/sandbox.rs and map its cell in side_tab_at
- [ ] Default right column to at least 42 columns in renderer/columns.rs
- [ ] Update slash menu text, empty messages and desktop const names
- [ ] Update terminal tests and add full-label, icon-click and column-width tests
- [ ] Add desktop test: full side-bar labels at common window sizes, channel too
- [ ] Update STYLEGUIDE (record the icon choice) and docs/*.md SANDBOX mentions
- [ ] Write changelog.d fragment named after the branch
- [ ] fmt, clippy -D warnings, tests of aura-ui/aura-ui-terminal/aura-desktop, file size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How the bar works today

The row in question is the side panel's header bar (`SidePanelTab` in `crates/ui/aura-ui-terminal/src/app/processes/side_tab.rs`). With no channel open it labels SANDBOX, REPO, PROCESSES, TRACE and TASKS, then shows HOST as a `🖥` icon tab, then the `*` scope button and the `⤢` expand button. With a channel open it labels MEMBERS, INFO, QUEUE, TASKS and HISTORY and has no buttons.

- **Terminal:** `TabLayout` (`app/tab_bar.rs`) gives every tab the same cell width, set by the widest label. PROCESSES has 9 letters, so it sets every cell's width. When that doesn't fit, the bar switches to three-letter labels (SBX, PRC, TRC…).
- **Desktop:** `chrome::tabs::TabStrip::place_labels` packs boxes as wide as their labels. If all the long labels don't fit, it uses the short ones.

The right column opens at 24% of the width (`renderer/columns.rs`). That is 36–37 columns at a 150-column terminal or the desktop's default 1320×860 window, and about 28 at 120 columns. I measured the bar at those widths:

- **Terminal, outside a channel:** four labels plus the end buttons need about 36 columns, even with tight buttons. Five labels can't fit at any common width.
- **Desktop, at the default 14 pt font:** labels are 7.2 px a letter plus one letter of padding on each side, and icon squares are 28 px plus a 3 px gap. The four square buttons take about 124 px. FILES, REPO, TRACE and TASKS need about 202 px. A 37-column bar has about 294 px. So even with one more icon, the labels miss by about 4 columns.

So one icon is needed, and on its own it isn't enough. The right column also has to open a little wider by default.

## Decisions

- **PROCESSES becomes the icon tab.** It has the longest label, and in the terminal the longest label sets every cell's width. Without it, the widest label is 5 letters. Its job (live turns, agents and commands running) has a clear Carbon icon: `activity`, a pulse line. It becomes a new `Icon::Activity`, added to the end of `Icon::ALL` at codepoint U+10F024, with the terminal fallback glyph `∿`. FILES would read even more clearly as a folder icon, but that saves only 5 columns and leaves PROCESSES setting the terminal's cell width, so the row still wouldn't fit.
- **Where the icon goes:** in its own cell just left of HOST. That follows the agents panel's lead-icon pattern (ARCHIVE and INTEGRATIONS before BENCH). The bar reads `│FILES│REPO│TRACE│TASKS│ ∿ │ 🖥  │ * │ ⤢ │`.
- **No tooltip:** icon tabs have no tooltip or hover label anywhere in the app (the STYLEGUIDE says an icon tab "shows no name under it"), so PROCESSES gets none either. Its hover, active and accent styles are the shared icon-tab ones that HOST already uses.
- **Wider right column:** the default width becomes `max(24%, 42 columns)`, still capped by the room the Chat panel's minimum leaves. A divider the user dragged is left alone. 42 columns fit FILES, REPO, TRACE and TASKS with padded buttons in the terminal (24 of the 25 columns the tabs get). They fit the five channel labels too, using the tight fit. They also fit the desktop row (about 202 of 212 px at 1280–1320 px windows). Above about 175 columns, 24% is already wider, so nothing changes there. A desktop test checks every common window size, and the constant goes up if that test says so.
- **Internal rename:** the variant `SidePanelTab::Sandbox` becomes `SidePanelTab::Files` (about 25 call sites, all in the UI crates). The sandbox data model stays as it is: `App::sandbox`, `SandboxRow`, `UiCommand::SetSandboxRoot`, `UiEvent::ListSandbox`, `renderer/sandbox.rs` and the like. Those names are the engine's sandbox concept, not the tab's, and renaming them would cross crates for no user-visible gain.
- **Narrow bars keep the fallback:** a bar dragged narrower than the default still falls back to short labels. FILES's short label is `FLS`.

## Changes in the terminal UI (`aura-ui-terminal`)

- In `side_tab.rs`:
  - Rename the variant and set its label to `FILES` and its short label to `FLS`.
  - Reorder `OUTSIDE_CHANNEL` to Files, Repo, Trace, Tasks, Processes, Host, so it matches the drawn order.
  - Set `LABELLED` to Files, Repo, Trace and Tasks.
  - Make `icon()` return `Icon::Activity` for Processes.
  - Add `lead_icon_tabs(channel_open)`, which returns `[Processes]` outside a channel and nothing inside one.
  - Update the doc comments.
- In `renderer/sandbox.rs`, use `header::bar_end_led` with the Processes glyph from `app.icon(Icon::Activity)`, and pass the lead `IconTab` into `Tabs.lead_icons`, as `renderer/agents/mod.rs` does. Record the lead cells for the pointer. Update the module doc. Change the empty messages to "The workspace is empty." and "No workspace yet.".
- In `app/panel_areas.rs` and `app/processes/mod.rs`, add a `side_lead_icon_tabs` area and its setter, and make `side_tab_at` map clicks and hover on it to Processes.
- In `renderer/columns.rs`, add the `FULL_SIDE_TABS_WIDTH` minimum to the default right-column width, with a comment saying why.
- In `app/slash_menu.rs`, change the `/files` description to "Toggle Files panel". Keep `sandbox` as a hidden alias in `slash/panels.rs` for muscle memory.
- Rename every `SidePanelTab::Sandbox` to `SidePanelTab::Files` across `aura-ui-terminal` and `aura-desktop`, including the `SANDBOX` const in `shell/snapshot/panel_lists.rs`.

## Changes in the icon set (`aura-ui`)

- Add `["ACTIVITY", "activity"]` to `scripts/gen_carbon_icons.mjs`, then rerun it with `node repos/aura-harness/scripts/gen_carbon_icons.mjs` (the CDN can be reached from this machine) to regenerate `src/icon/carbon.rs`.
- Add `Icon::Activity` to `icon/mod.rs`: its variant, its `ALL` entry, its fallback, hosted codepoint, Carbon name and data. Update `assets/carbon/NOTICE.md` if it lists the icons taken.

The desktop already draws side-panel icon tabs through `SidePanelTab::icon` and `PaneChrome::lead_icon_tabs`, so it needs no chrome code changes.

## Tests

- `app/tab_bar.rs`: change the fixture labels to FILES/FLS and keep the fit assertions.
- `side_tab.rs`: new tests for the following.
  - The labelled tabs are FILES, REPO, TRACE and TASKS.
  - Processes is a lead icon tab with `Icon::Activity`.
  - At 42 columns, laid out through the bar end, neither the outside-channel bar nor the channel bar uses `TabFit::Short`, and every cell's label equals `label()`.
- `renderer/tests/side_panel.rs`, `panel_buttons.rs`, `channels.rs` and `renderer/header/tests.rs`:
  - Look for `FILES` instead of `SBX` or `SANDBOX`.
  - Update the bar-width assertions (four labelled cells, then the `∿`, `🖥`, `*` and `⤢` cells).
  - Assert that the full labels show at 120 and 150 columns.
  - Assert that clicking the `∿` cell opens PROCESSES.
  - Drop the old `!contains("FILES")` assertion.
- `renderer/columns.rs`: a unit test that the default right column is at least 42 columns at 120 and 150 columns and stays 24% at 240.
- Fix any other tests that assumed the old right-column width; `cargo test` will show which.
- `aura-desktop`: a new test, for example in `shell/snapshot/` beside `gaps.rs`, that seeds a stage at each common window size. Those are 1280×800, 1320×860, 1440×900, 1920×1080 and 2880×1800 at 2×. It checks the following.
  - The side bar's label boxes read FILES, REPO, TRACE and TASKS.
  - PROCESSES is a lead icon.
  - HOST is the end icon.
  - With a channel open, the bar reads MEMBERS, INFO, QUEUE, TASKS and HISTORY in full.

  It reads the layout through a `#[doc(hidden)]` accessor if one is needed.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: rewrite the side-panel bar section, including the diagram, to cover FILES and the PROCESSES `∿` icon. Record the choice and its reason, the 42-column minimum and the fact that there's no tooltip. Also update the SANDBOX mentions in the lists sections and the narrow-bars note.
- `docs/architecture.md`, `docs/cli.md`, `docs/design-system.md`, `docs/development.md` and `docs/running.md`: change SANDBOX (the tab) to FILES. Leave `CHANGELOG.md` and existing fragments alone.
- Add the fragment `repos/aura-harness/changelog.d/<branch-suffix>.md`, named after the branch `git_start_task` creates.

## What could collide

- RUS375 (collapse and expand animations) may touch `renderer/columns.rs`. My edit there is limited to the default-width line and one constant.
- Widening the right column narrows the Chat panel by up to 14 columns at 120–175-column widths. That may shift the layouts RUS373's input tests use, so I'll fix my own test fallout and mention this in the report.
- I won't touch the to-do drawer, queue rows, the input section or the animations.

## Checks before shipping

Run from `repos/aura-harness`:

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
