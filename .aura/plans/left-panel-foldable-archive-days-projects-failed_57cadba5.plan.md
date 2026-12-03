---
name: 'Left panel: foldable ARCHIVE days, PROJECTS failed dot'
overview: Make the agents panel's ARCHIVE day headings fold the way the channel panel's day headings do (shared `days.rs` rows and `day_heading`), and replace PROJECTS' red `!` on a failed agent with the red failed `StatusDot`. All of it lives in `aura-ui-terminal`. The desktop paints that crate's views, so it changes with it, and gets tests that show it.
created_at: 2026-12-02T22:03:54Z
author: 4486d27a7311eb592c03f6f5d04e126ac1b3c932833cbfbee22e369161f8c8a1
model: claude/claude-opus-5-5
machine: aura-rus246-4486
todos:
- id: start
  content: 'git_start_task: left panel archive day folds and projects dot'
  status: pending
- id: archive-days
  content: 'Add archive/days.rs: dated ArchiveRow::Day, day_rows reuse, folds on ProjectList, hit test, scroll'
  status: pending
- id: archive-input
  content: Wire click and HoverTarget::ArchiveDay through apps/mod.rs, hit_targets.rs, panel_input.rs
  status: pending
- id: archive-render
  content: Draw ARCHIVE days with day_heading (one row, hover, fold)
  status: pending
- id: projects-dot
  content: Replace FAILED_ICON with the failed StatusDot in projects.rs; drop the const
  status: pending
- id: tests
  content: Split archive tests, add day-fold tests; update list_rows, agent_failures, agent_error_red
  status: pending
- id: desktop-tests
  content: 'Add desktop tests: archive day folds by click, failed PROJECTS dot'
  status: pending
- id: docs
  content: Update STYLEGUIDE, list_heading doc, day_heading doc, archive docs; add changelog entry
  status: pending
- id: gates
  content: Run fmt, clippy -D warnings, crate tests, file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Left panel: foldable ARCHIVE days, PROJECTS failed dot

Make the agents panel's ARCHIVE day headings fold the way the channel panel's day headings do (shared `days.rs` rows and `day_heading`), and replace PROJECTS' red `!` on a failed agent with the red failed `StatusDot`. All of it lives in `aura-ui-terminal`. The desktop paints that crate's views, so it changes with it, and gets tests that show it.

## Todos

- [ ] git_start_task: left panel archive day folds and projects dot
- [ ] Add archive/days.rs: dated ArchiveRow::Day, day_rows reuse, folds on ProjectList, hit test, scroll
- [ ] Wire click and HoverTarget::ArchiveDay through apps/mod.rs, hit_targets.rs, panel_input.rs
- [ ] Draw ARCHIVE days with day_heading (one row, hover, fold)
- [ ] Replace FAILED_ICON with the failed StatusDot in projects.rs; drop the const
- [ ] Split archive tests, add day-fold tests; update list_rows, agent_failures, agent_error_red
- [ ] Add desktop tests: archive day folds by click, failed PROJECTS dot
- [ ] Update STYLEGUIDE, list_heading doc, day_heading doc, archive docs; add changelog entry
- [ ] Run fmt, clippy -D warnings, crate tests, file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The left panel lives in `repos/aura-harness/crates/ui/aura-ui-terminal`. The desktop (`crates/surface/aura-desktop`) has no panel code of its own. It paints the `PaneView`s that crate builds and sends pointer hits back through `panel_target_at` and `panel_press`. A change to the terminal crate is therefore a change to both. RUS238's q754 and q757 relied on the same fact and added only desktop tests.

RUS238's day headings are built from shared pieces:
- `app/days.rs` has `day_rows` and `row_of_item`. They turn a per-item list of days into heading and item rows, leave out the items of a folded day, and find the row that stands for an item.
- `renderer/day_heading.rs` has `day_heading(day, open, first, hovered)`, the foldable `ListHeading`. MEMBERS' ARCHIVED uses it with `HeadingGap::None`, so the heading is one row.
- A click on a heading folds it. The pointer lights it through its own hover target (`ChannelQueueDay`).

The ARCHIVE tab (`app/apps/archive/mod.rs`, `renderer/agents/archive.rs`) builds its own rows instead. `ArchiveRow::Day(String)` is a label, drawn with `ListHeading::plain`. A click on it does nothing, and nothing folds.

**About the keyboard.** The right panel's headings fold by click only. Since 8f809d28 ("no panel is ever selected"), every key goes to the chat input or the centre view (`keys/normal.rs`: "No panel holds the keys"). No key reaches a right-panel heading, in the terminal or on the desktop, which forwards keys to the same `handle_key`. "The same as the right panel" therefore means click to fold, with hover lighting. I will not add a keyboard path the right panel doesn't have, and I'll say so in the report. The Archive's module doc says "Space on it ... opens it", but no key handler does that. I'll fix that stale line.

## Fix 1: ARCHIVE day headings fold

**App side.** A new `app/apps/archive/days.rs` keeps `archive/mod.rs` under 500 lines:
- `ArchiveRow::Day` carries `Option<NaiveDate>` instead of a label, as `DayRow::Day` does, and `ArchiveRow` becomes `Copy`. The heading is named when it is drawn, as the right panel names its days.
- `archived_days()` makes one pass over the archived agents. It gives each agent its head's day (the depth-0 agent over it), so spawns stay under their head, as they do today.
- `archive_rows()` maps the shown agents (`shown_archived`, which already respects agent folds) to their days. It calls the shared `day_rows` with `archive_day_open` and maps `DayRow` back to `ArchiveRow`. `archive_rows_at` and `archive_day` go; `day_name` is already tested in `days.rs`.
- The fold state is a new `folded_archive_days: HashSet<Option<NaiveDate>>` on `ProjectList` (`app/project_list.rs`), next to `opened_archived`. Every day starts open, and the state is kept while another app is in front. This mirrors `SectionFolds`, but the Archive is not per channel, so it needs no channel key.
- `toggle_archive_day(day)` flips a day. The highlight stays on its agent, as in the right panel, where the highlight is never on a day.
- `archive_row_at(column, row) -> Option<(usize, ArchiveRow)>` is the one hit test. `archived_row_at` (agents only, used by the menu) and a new `hovered_archive_row` are built on it.
- `sync_archived_scroll` finds the highlighted agent's row with the shared `row_of_item`. When its day is folded, that row is the day's heading. It keeps pulling a day heading in above the first agent of a day only when the highlighted row is an agent.

**Clicks and hover.**
- `click_archived_row` folds or opens the day on a heading. On an agent it does what it does today: the marker folds the agent, and the rest of the row opens its chat.
- A new `HoverTarget::ArchiveDay(usize)` (by row in the list, like `ChannelQueueDay`) goes in `app/hit_targets.rs`. `app/apps/mod.rs` returns it from `hovered_agents_panel`. `app/panel_input.rs` maps it to `Pane::Agents` in `hover_pane`. `kind_of` falls through to `Chrome`, as `ChannelQueueDay` does. The desktop's pointer then lights and clicks the heading through the same path.
- A right click on a heading opens no menu, as before.

**Renderer.** `renderer/agents/archive.rs` enumerates rows before it skips to the first one on screen, so each heading knows its row. It draws `day_heading(day, open, false, hovered).with_gap(HeadingGap::None)`, exactly as MEMBERS' ARCHIVED does. The heading stays one row, so scrolling and hit testing still count one row per entry. The module doc diagram shows the chevron.

## Fix 2: a failed agent's dot on PROJECTS

In `renderer/agents/projects.rs`, `agent_icon` draws `StatusIcon::new(StatusDot::Failed.glyph(), StatusDot::Failed.color(theme))` instead of `FAILED_ICON`. That is the red `●` the channel panel's `member_dot` uses, and its colour is the same `theme.colors.error` that `failure_color` returns. The precedence does not change: a busy spinner comes first, then the failed dot, then the fold marker. `FAILED_ICON` in `renderer/agents/mod.rs` has no other user, so it goes. The cloud's `☁!` while a node update failed (`UPDATE_FAILED_MARK`) is a different signal and stays.

## Tests

- `app/apps/archive/tests.rs` becomes `archive/tests/mod.rs` (unchanged, helpers `pub(super)`). The day tests move into a new `archive/tests/days.rs`:
  - The rows test is rewritten with dates.
  - Folding a day keeps its heading, drops its agents and spawns, leaves the other days, and opens again.
  - A click on `▾  TODAY` folds it to `▸  TODAY`, opens no chat, and a second click opens it.
  - The pointer on a heading gives `HoverTarget::ArchiveDay(row)`.
  - A highlight inside a folded day scrolls to its heading.
- `renderer/tests/list_rows.rs`: the day heading's chevron sits in the agents' icon column and its label where names start.
- `renderer/tests/agent_failures.rs` and `agent_error_red.rs`: the failed PROJECTS icon is `●` in the Stop button's red, not `!`.
- Desktop `shell/snapshot/panel_lists.rs`: a new test clicks the ARCHIVE's first day heading in the window. The chevron turns, that day's agent leaves the list, the other day stays, and `same_both_ways` checks it paints from the view.
- Desktop `panel_projects.rs`: the failed `Reviewer` item's icon is the failed dot.

## Docs and changelog

- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (small edits only):
  - The failed-agent bullets say "red dot" instead of `!`.
  - The day-headings bullet adds the agents panel's ARCHIVE.
  - The List headings bullet no longer gives ARCHIVE as the plain-heading example.
- `aura-ui-widgets/src/components/list_heading.rs`: a doc-only edit drops ARCHIVE as the plain-heading example; INTEGRATIONS' vault still uses plain headings.
- `renderer/day_heading.rs` module doc names ARCHIVE.
- Changelog entry: `repos/aura-harness/changelog.d/<branch>.md`.

## Gates and coordination

From `repos/aura-harness`:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal -p aura-ui-widgets -p aura-desktop`
- `bash scripts/check_file_size.sh`

Every touched `.rs` file stays under 500 lines (`panel_lists.rs` is 411 and gains about 30), and every function stays under 50. Shared files touched: STYLEGUIDE and the `list_heading.rs` doc. Both edits are a line or two, away from RUS234's icons and RUS244's chat panel. If the merge queue reports an overlap, I'll agree an order with them before I ship again.
