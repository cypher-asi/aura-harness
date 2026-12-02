---
name: Collapsible headers in channel panel tabs
overview: Use RUS235's `components::ListHeading` as a foldable heading in the channel side panel. INFO's sections fold, QUEUE, HISTORY and MEMBERS' ARCHIVED are grouped under foldable day headings (TASKS' existing day headings fold too), and member rows get a status dot in place of `@`. One change to `aura-ui-terminal` covers both the terminal and the desktop.
created_at: 2026-12-02T20:19:45Z
author: 57e830ac8e42b081dcea8ec3e0291ee5abde66e362c384e74d7020c54171c2ac
model: claude/claude-opus-5-5
machine: aura-rus238-57e8
todos:
- id: start
  content: git_start_task for collapsible channel panel headers
  status: pending
- id: shared
  content: Add day helpers, SectionFolds, InfoState, day_heading and new hover targets
  status: pending
- id: info
  content: Rebuild INFO as a list with foldable section headings, click and hover
  status: pending
- id: history
  content: Group HISTORY by day with foldable day headings
  status: pending
- id: queue
  content: Group QUEUE by day with mixed-height rows; split channel_queue/mod.rs
  status: pending
- id: archived
  content: Group MEMBERS' ARCHIVED by day under foldable headings
  status: pending
- id: dots
  content: Add the status dot to member, archived and INFO agent rows
  status: pending
- id: tasks
  content: Make TASKS day headings foldable
  status: pending
- id: tests-docs
  content: Add and update tests, STYLEGUIDE and changelog entry
  status: pending
- id: gates
  content: Run fmt, clippy, tests and file-size check
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Collapsible headers in channel panel tabs

Use RUS235's `components::ListHeading` as a foldable heading in the channel side panel. INFO's sections fold, QUEUE, HISTORY and MEMBERS' ARCHIVED are grouped under foldable day headings (TASKS' existing day headings fold too), and member rows get a status dot in place of `@`. One change to `aura-ui-terminal` covers both the terminal and the desktop.

## Todos

- [ ] git_start_task for collapsible channel panel headers
- [ ] Add day helpers, SectionFolds, InfoState, day_heading and new hover targets
- [ ] Rebuild INFO as a list with foldable section headings, click and hover
- [ ] Group HISTORY by day with foldable day headings
- [ ] Group QUEUE by day with mixed-height rows; split channel_queue/mod.rs
- [ ] Group MEMBERS' ARCHIVED by day under foldable headings
- [ ] Add the status dot to member, archived and INFO agent rows
- [ ] Make TASKS day headings foldable
- [ ] Add and update tests, STYLEGUIDE and changelog entry
- [ ] Run fmt, clippy, tests and file-size check
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How the panel works today

The channel side panel lives in `repos/aura-harness/crates/ui/aura-ui-terminal`. The desktop app (`crates/surface/aura-desktop`) does not have its own panel code. It paints each side panel from the `PaneView` the terminal UI hands over (`PaneView::draw`, `paint/panels.rs`) and sends clicks back through the terminal's hit tests. Its fold animation finds the chevron glyphs `▸`/`▾` by themselves. So every change below goes in the terminal crate, and the desktop gets it automatically. The desktop snapshot tests (`shell/snapshot/panel_*.rs`) check that both front ends paint the same thing.

MEMBERS already uses the shared heading: `channel_archive::section` draws `ListHeading::foldable(..).with_gap(..).with_hover(..)` for ACTIVE and ARCHIVED. Each heading takes two rows, its own and a blank one, which matches a member's two rows (`CHANNEL_MEMBER_ROWS`), so clicks can still be found by dividing by the row height. Which sections are folded is remembered per channel (`ChannelState::active_folded`/`archive_open`), and a click on a heading toggles it (`click_channel_member` → `toggle_section`). The other tabs will copy this behaviour.

- INFO (`renderer/channel_info.rs`) is an info document (`Info`/`InfoDoc`, `BodyView::Document`) with plain section titles and no click handling.
- QUEUE (`renderer/channel_queue/`, `app/apps/channels/queue.rs`) is a document head plus entries of exactly 4 rows, scrolled by entry index. There is no grouping.
- HISTORY (`renderer/channel_history.rs`, `app/apps/channels/history/`) lists items of 2 rows, scrolled by item index. There is no grouping.
- MEMBERS' ARCHIVED lists archived members in the order they joined. Each `AgentSummary` has an `archived_at_ms`.
- TASKS already shows plain day headings (`TaskRow::Day`, `ListHeading::plain`).
- Day labels come from `app/days.rs`: `day_name` gives Today, Yesterday, `Wednesday, September 16 2026`, or Earlier. ListHeading shows them in capitals.

## Shared pieces

- `app/days.rs` gets `rfc3339_day(&str) -> Option<NaiveDate>` (local day) for QUEUE's `queued_at`. It also gets a small `day_runs` helper that splits an ordered list into runs of consecutive items on the same day. A new header starts whenever the day changes, the same way `archive_rows_at` works.
- A new `app/apps/channels/folds.rs` holds `SectionFolds`, the per-channel fold state: the set of folded `(channel id, DayList, Option<NaiveDate>)` and the set of folded `(channel id, InfoSection)`. `DayList` is `Queue | History | Archived` and `InfoSection` is `Channel | Coordinator | Members | Project | Placement`. Everything starts open. Methods: `day_open`, `toggle_day`, `info_open`, `toggle_info`. `ChannelState` gets one new field, `folds`, which keeps `channels/mod.rs` (491 lines) under the 500-line limit.
- A new `renderer/day_heading.rs` holds `day_heading(day, open, first, hovered) -> ListHeading`: a foldable heading with the `day_name` label. The first heading of a list has its blank row below it, as ACTIVE does. Later ones have it above, as ARCHIVED does. Each heading is two rows, like MEMBERS' headings.
- New hover targets in `app/hit_targets.rs`: `ChannelInfoHeading(InfoSection)` and `ChannelQueueDay(usize)`. They are mapped to `Pane::Side` in `panel_input.rs`. They fall under `TargetKind::Chrome`, the kind for rows that are not list items.

## INFO: foldable sections

`channel_info.rs` becomes a list of one-line rows instead of a document, so that `ListHeading` sits in the same columns as on MEMBERS: chevron in the icon column, label where names start.

- Each section is `ListRow::Heading(ListHeading::foldable(title, open))` with a `ListRow::Blank` before every section except the first. Its body follows only while it is open.
- Body text is still laid out with `Info` (side panel, at `text_width`). Each line is shifted right by the old side padding so the text stays at column 4, under the heading label. Each line goes in as its own `ListRow::Lines`.
- COORDINATOR, and a new list of the members under MEMBERS (`N agents` as a quiet first line, then one row per top-level member), are one-line `ListItem`s with the agent dot (see below) and the member code at the right. This gives MEMBERS something to fold.
- It draws with `Body::new` plus `app.document_band` (flat band, as before, so the desktop test `a_channels_info_paints_from_its_view_and_its_menu_from_the_grid` still holds) and `draw_rows`. It still calls `set_document_rows` so drag selection keeps working.
- The renderer records the on-screen rectangle of each heading. A new `app/apps/channels/info.rs` (`InfoState`: scroll and heading areas, replacing `info_scroll`; the INFO functions move here from `side.rs`) adds `click_channel_info` and `hovered_channel_info`. These are wired into `processes/mod.rs` where `SidePanelTab::ChannelInfo` is a no-op today. A right click still opens the channel menu.

## HISTORY and QUEUE: day groups

**HISTORY.** A `HistoryRow { Day(Option<NaiveDate>), Item(usize) }` list is built from `channel_history()` (newest first, grouped by the local day of `at_ms`; 0 counts as unknown). Items in a folded day are left out. Every row is still `HISTORY_ROWS` (2) tall, so the hit test stays `scroll + dy / 2`. Only `scroll` and `ChannelHistoryRow(n)` change: both now count rows. `selected` stays an item index, and scrolling follows its row, or its day's row when that day is folded. A click on a day toggles it. A click on an item jumps to it, as before.

**QUEUE.** A `QueueRow { Day(Option<NaiveDate>), Entry(usize) }` list is built from the entries, grouped by `rfc3339_day(queued_at)`. Days are 2 rows tall and entries `QUEUE_ROWS` (4), so this uses mixed heights the way TASKS does (`lines.rs`):

- `scroll` becomes a row index. A new `queue_rows.rs` next to `queue.rs` holds the row list, the line offset of a row (for `channel_queue_view` and the scrollbar), and a hit test that walks the rows. That hit test returns either an entry (`ChannelQueueRow`, used for links and fill as today) or a day (`ChannelQueueDay`).
- A click on a day toggles it. Links are checked first, as today.
- `draw_entries` walks the rows from `first`, adding heading lines through a new `Drawn::add_lines` and entries through `entry_rows` at the running line offset. It asks for older merges once the last row is on screen.
- `renderer/channel_queue/mod.rs` (494 lines) is split: the list drawing (`render_list`, `draw_entries`, `show_entries`, `entry_state`) moves to `channel_queue/list.rs`.

## MEMBERS' ARCHIVED by day

ARCHIVED's open body becomes day headings, each over its archived members, newest day first (stable sort on `archived_at_ms`, newest first). Day headings use reserved indexes the same way `ACTIVE_HEADER = usize::MAX` does: a `DAY_HEADER_BASE` range in `app/apps/channels/archive.rs`, with `archive_day_at(index)` looking up which day an index stands for. `section_header` and `toggle_section` learn about them, so `click_channel_member` folds a day with no other change. `member_at` already returns `None` for those indexes. `channel_archive::row` draws them with `day_heading` (blank row above, so 2 rows tall like every other MEMBERS row).

## Agent dot

A new `member_dot(app, member, theme) -> StatusIcon` in `channel_side.rs`, built on the existing `components::StatusDot`:

- failed: `●` in error
- working: `◐` (Busy)
- anything else: neutral `●` in muted

In MEMBERS it replaces the `@` of a member and the failure cross. The spinner while a member works and the `▸`/`▾` of a member with subagents stay, because they are the live status and a control. Subagents keep their tree elbow. Archived members get the muted `●`. INFO's coordinator and member rows use the same dot. Doc comments that mention `@` are updated.

## TASKS

`TaskRow::Day` gets an `open` flag, and `TaskList` gets a folded-days set. `build_rows` skips the sections of a folded day. The renderer draws `ListHeading::foldable`. A click on a day row, or Enter on it, toggles it. With this, every day heading in the panel folds the same way.

## Scope and coordination

I'm not touching the left panel's ARCHIVE tab (`renderer/agents/archive.rs`). It belongs to RUS237's left-panel area and already groups by day. I read "the archive list" as this panel's archived members, and will list the ARCHIVE tab in the report as a possible follow-up. `ListHeading` itself is not changed, so RUS235's component stays as it landed. On the desktop, INFO stays at grid pitch, as it is today.

## Tests, docs and gates

- Unit tests:
  - `day_runs` and `rfc3339_day`.
  - Toggling each fold (INFO section, HISTORY day, QUEUE day, archived day, TASKS day) hides and shows its rows, and the fold is remembered per channel.
  - Clicks and hover land on the right row with mixed heights in QUEUE.
  - Day labels read Today, Yesterday and then dates.
  - Member rows show the dot with the right colour.
- Existing renderer tests in `renderer/tests/channel_*.rs`, `app/tests/` and the desktop snapshot tests (`panel_items.rs`, `panel_rest.rs`, `panel_docs.rs`) get updated for the new rows.
- `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (INFO/QUEUE/HISTORY paragraphs) is updated. The changelog entry goes in `repos/aura-harness/changelog.d/collapsible-headers-in-channel-panel-tab-rus238.md`.
- Gates, run from `repos/aura-harness`:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal -p aura-ui-widgets -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- Then `git_ship` and a short report to COO2.
