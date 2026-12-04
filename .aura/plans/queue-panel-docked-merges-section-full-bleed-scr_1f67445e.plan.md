---
name: 'Queue panel: docked merges section, full-bleed scroll, aligned first headers'
overview: Move QUEUE's "Merges into main" row into its own section docked at the bottom of the panel, under a rule like IN FLIGHT. Let the queue list run from the top border to that section, ending flush when scrolled to the end. Paint every side panel's first heading at one fixed height, so it lands on the same pixels on every tab.
created_at: 2026-12-04T15:27:00Z
author: c21892610e750e23677adcaa2d0111ae3fcd877f6aa8a3329014e8daefa1b139
model: claude/claude-opus-5-5
machine: aura-rus351-c218
todos:
- id: start
  content: git_start_task for the queue panel work
  status: pending
- id: dock-target
  content: Add target::dock and dock Merges into main below IN FLIGHT; empty queue note on top
  status: pending
- id: drop-led
  content: Remove list_items_led/fit_led, the lead Head in list.rs, and their tests
  status: pending
- id: full-bleed
  content: List runs to the rule; older-merges note in the scroll; end-flush line offset in Drawn, hit tests and top line
  status: pending
- id: queue-heads
  content: shape_list_band with day-heading lines for QUEUE's band
  status: pending
- id: lead-band
  content: ListBand::lead set in shape_list_band; RowPitch paints a leading heading unscaled
  status: pending
- id: tests-ui
  content: Update and add aura-ui-terminal queue, list_padding and list_bands tests
  status: pending
- id: tests-desktop
  content: Update panel_rest queue test; add pitch lead and cross-tab first-heading pixel tests
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE and add changelog.d entry
  status: pending
- id: gates
  content: fmt, clippy, tests for both crates, check_file_size.sh
  status: pending
- id: ship
  content: git_ship, resolve conflicts with the header animation work if warned, report queue id
  status: pending
---

# Queue panel: docked merges section, full-bleed scroll, aligned first headers

Move QUEUE's "Merges into main" row into its own section docked at the bottom of the panel, under a rule like IN FLIGHT. Let the queue list run from the top border to that section, ending flush when scrolled to the end. Paint every side panel's first heading at one fixed height, so it lands on the same pixels on every tab.

## Todos

- [ ] git_start_task for the queue panel work
- [ ] Add target::dock and dock Merges into main below IN FLIGHT; empty queue note on top
- [ ] Remove list_items_led/fit_led, the lead Head in list.rs, and their tests
- [ ] List runs to the rule; older-merges note in the scroll; end-flush line offset in Drawn, hit tests and top line
- [ ] shape_list_band with day-heading lines for QUEUE's band
- [ ] ListBand::lead set in shape_list_band; RowPitch paints a leading heading unscaled
- [ ] Update and add aura-ui-terminal queue, list_padding and list_bands tests
- [ ] Update panel_rest queue test; add pitch lead and cross-tab first-heading pixel tests
- [ ] Update module docs, STYLEGUIDE and add changelog.d entry
- [ ] fmt, clippy, tests for both crates, check_file_size.sh
- [ ] git_ship, resolve conflicts with the header animation work if warned, report queue id

<!-- end of generated header: edit below -->

## How the panel works today

QUEUE is drawn by `crates/ui/aura-ui-terminal/src/renderer/channel_queue/`. `list.rs::render_list` first docks IN FLIGHT at the bottom (`in_flight::draw`, with a rule from `chrome::render_divider` above it). It then keeps two footer rows for "N older merges" and puts the target row on the list's first row through `App::list_items_led`. The rows under it are drawn line by line (`rows::Drawn`) and handed to the desktop as a single `ListRow::Lines` view (`show_entries`). With no merges, `target::render_empty` draws the target row and a note as one plain list.

On the desktop each list is a `ListBand` (`app/list_bands.rs`) painted by `aura-desktop/src/paint/bands/pitch.rs::RowPitch`. The drawn rows are scaled by one factor so they fill the band. Headings (`ListBand::heads`) are `single` tall and items' lines are `tall`. So the first heading's painted height depends on the factor, which changes with the tab's item pitch and with how many headings are on screen. INFO is a flat band whose headings are a grid cell tall. That is why the first heading moves between MEMBERS, INFO, QUEUE, TASKS and HISTORY even though it always sits on the body's first grid row. The earlier fix (commit 571491995a) only gave TASKS and HISTORY the same item pitch.

## Part 1: Merges into main as a docked bottom section

- Add `target::dock(frame, (area, inner), app, pen, queue)`. When the target is known and the body has at least 3 rows, it takes the body's last row for the target row and the row above it for a rule (`render_divider`, the same one IN FLIGHT uses). It draws the row as a one-row list: `Body::list` plus `draw_list`, with `ListRow::Lines(vec![line])`. That keeps the row's desktop band, hover fill and hosted icon buttons. It returns the rows left above the rule and the row's button links.
- `render_channel_queue` docks the target first. IN FLIGHT then docks above it in the rows left, and the list or the empty note fills the rest. The order from the bottom up is: the target section, then IN FLIGHT, then the list. **Decision:** "Merges into main" is the panel's very last section, and IN FLIGHT sits right above it.
- With no merges, the note (last clear plus "No merges yet…") is drawn as a plain list at the top, with the docked target under it. Without a known target, the note alone shows, as it does today.
- Drop the lead from the list. Remove `lead`, the `Head` type and the head handling in `show_entries`. Remove `App::list_items_led` and `ListPitch::fit_led`, and their tests in `app/list_bands/tests.rs`, now that nothing uses them. The target's button links still join the entry links in `set_channel_queue_marks`.
- Update the module docs and diagrams in `channel_queue/mod.rs`, `target.rs`, `list.rs` and `in_flight.rs`, and the QUEUE section of `STYLEGUIDE.md`.

## Part 2: Full-bleed list scrolling

The list now runs from the first row under the top border to the docked rule, with no rows held back. That matches the chat's no-gap fix in commit 8236fbbd09.

- "N older merges" becomes part of the scrolled content: a blank line and the note right after the last row. It is counted in the scrollbar's total. `sync_channel_queue_rows` is given `visible - 2` lines while older merges exist, so the note can always be scrolled into view.
- **End flush:** the first line shown is the smaller of `queue_line_of(first)` and `total_lines - visible`. If that lands inside a row, drawing starts at that row and drops its first `skip` lines. Scrolled to the end, the last line then sits on the rule, and scrolled to the top, the first heading sits on the top border.
- `rows::Drawn` takes `skip`. It shifts link rows up by it, drops links that scroll off, and drains the skipped lines in `finish`.
- The queue state keeps the drawn top line, next to `rows_area` in `app/apps/channels/queue.rs`. `channel_queue_top_line` returns it, which drag-scroll uses. `channel_queue_row_at` looks rows up by absolute line: `days::row_at_line(rows, QUEUE_ROWS, (0, top + line))`.
- `draw_entries` hands the desktop the body's rows and the lines drawn. It calls `app.shape_list_band(body.rows(), heads, None)`, with `heads` set to the drawn line of each day heading, so QUEUE's day headings are painted a single-line row tall like the other tabs' headings.

## Part 3: The first heading lands on the same pixels on every tab

- Add `pub lead: Option<u16>` to `ListBand`, set to `None` in `ListBand::new`. This is the height a band's first row is painted, unscaled, when that row is a heading.
- `App::shape_list_band` sets `lead = Some(pitch.tall(1))` when the band's heads start at row 0. That covers MEMBERS, TASKS, HISTORY, INFO (flat band, through `draw_list`) and now QUEUE, plus any other list that starts with a heading.
- `RowPitch::of` in `aura-desktop/src/paint/bands/pitch.rs`: with a lead, row 0 is exactly `lead` pixels tall from `-rise`. The other rows are scaled by `(span - lead) / (nominal - lead)`. The lead is ignored when it would not fit the span. `nominal` adds the lead first and then the other rows. `top`, `row_at` and the brushes already go through `nominal` and `top`, so the pointer mapping follows on its own.
- Bands built directly in the desktop tests (`heights.rs`, `led.rs`) have no lead, so their expected pixels stay the same.

## Tests

- **aura-ui-terminal, channel queue tests:** update the queue tests that assume the target row is on top: `channel_queue.rs`, `channel_queue_head.rs`, `channel_queue_actions.rs`, `channel_queue_clear.rs`, `channel_queue_links.rs` and `channel_queue_paging.rs`. Add new ones:
  - The target row is the body's last row with a rule right above it, under IN FLIGHT when merges are in flight.
  - The first day heading is on the body's first row.
  - A long queue scrolled to the end has its last line on the row above the docked rule. With older merges, the note is the last line.
  - Hovering and clicking an entry still hit the right row after an end-flush offset.
- **aura-ui-terminal, `list_padding.rs`:** replace the "target leads the band" assertion. Add a test that, at `DESKTOP` pitch, MEMBERS, INFO, QUEUE, TASKS and HISTORY each have a band starting on the body's first row, with `heads[0] == 0` and `lead == Some(ONE_LINE)`. Add `app/list_bands/tests.rs` cases for when `lead` is set.
- **aura-desktop, `paint/bands/tests`:** a led band with `lead` keeps row 0 exactly at the lead height, the rest fill the band, and the pointer maps through it.
- **aura-desktop, `shell/snapshot/panel_rest.rs`:** rewrite `queue_target_row_is_a_list_row_tall_with_the_first_day_under_it`. The target row is in its own band at the bottom and its hold button still holds the queue. Add a test that `band_row_span(band, …, 0)` of the first heading is identical across the five channel tabs.
- **Gates**, run from `repos/aura-harness`:
  - `cargo fmt --all -- --check`
  - `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`

## Shipping

Start with `git_start_task`. Add `repos/aura-harness/changelog.d/<branch-last-part>.md`. Ship with `git_ship`. Another member is changing the collapsible header component (`ListHeading` / `day_heading`) at the same time. If the queue reports a conflict there, pull main, resolve it on this branch and ship again. Report the queue entry id to COO2.

## What could go wrong

- A one-row target band between the rule and the bottom border is stretched to the space between the two strokes, about 36 px rather than 27 px. This is the same mechanism as every other band, and it is accepted.
- Bands that start with a heading anywhere in the app (for example CHANNELS groups) now paint their first heading exactly 27 px tall. The other rows absorb the difference by a fraction of a pixel each.
