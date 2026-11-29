---
name: QUEUE relative times
overview: QUEUE shows each merge's Queued and Finished times as relative times that become dates as they age, kept current by a timed redraw. Hovering a time shows its exact timestamp. The formatting lives in one shared helper in aura-ui-widgets, tested at every boundary. Shipped from the new branch aura/queue-relative-times-rus206, cut from main.
todos:
- id: helper
  content: Shared relative_time, exact_time, relative_time_changes, parse_time helper in aura-ui-widgets with boundary tests
  status: pending
- id: queue-times
  content: QUEUE uses the helper for Queued/Finished and records time areas and the next due instant
  status: pending
- id: hover
  content: Hover over a QUEUE time shows the exact timestamp
  status: pending
- id: redraw
  content: tick() redraws only when a QUEUE time is due; tests for the redraw and the hover
  status: pending
- id: ship
  content: STYLEGUIDE line, changelog fragment, fmt/clippy/tests, ship and report
  status: pending
---

# QUEUE relative times

QUEUE shows each merge's Queued and Finished times as relative times that become dates as they age, kept current by a timed redraw. Hovering a time shows its exact timestamp. The formatting lives in one shared helper in aura-ui-widgets, tested at every boundary. Shipped from the new branch aura/queue-relative-times-rus206, cut from main.

## Todos

- [ ] Shared relative_time, exact_time, relative_time_changes, parse_time helper in aura-ui-widgets with boundary tests
- [ ] QUEUE uses the helper for Queued/Finished and records time areas and the next due instant
- [ ] Hover over a QUEUE time shows the exact timestamp
- [ ] tick() redraws only when a QUEUE time is due; tests for the redraw and the hover
- [ ] STYLEGUIDE line, changelog fragment, fmt/clippy/tests, ship and report

<!-- end of generated header: edit below -->

## The shared helper

The new module is `crates/ui/aura-ui-widgets/src/components/relative_time.rs`, exported from `components`. It uses chrono, which the crate already depends on. Its rules are pure functions of the time and "now", so no test reads the clock.

- `relative_time(then: DateTime<Local>, now: DateTime<Local>) -> String` returns, in order:
  - `just now` under a minute;
  - `1 minute ago` / `N minutes ago` under an hour;
  - `N h ago` under a day;
  - `yesterday 14:32` for the previous calendar day;
  - `Nov 26, 14:32` in the same year;
  - `Nov 26 2023, 14:32` in an earlier year.
- "Under a day" is measured against `now - 24h`, and "yesterday" means the previous local calendar date. A time 20 hours ago that falls yesterday says `20 h ago`, as the brief orders it, and only times older than a day are named by date. A time in the future, from clock skew, says `just now`.
- `exact_time(then) -> String` returns the full stamp, `2024-11-27 20:31:05 +01:00`.
- `relative_time_changes(then, now) -> Option<Duration>` says when the text next changes. It is the next minute boundary while the text counts minutes, the next hour while it counts hours, and the 24-hour mark after that. `None` once the text is a date that no longer changes. Those are the only times a redraw is needed.
- `parse_time(rfc3339: &str) -> Option<DateTime<Local>>` lets callers holding RFC 3339 strings, like QUEUE, use it.
- **Tests** check every boundary on both sides, with a fixed `now`: 59 s / 60 s, 1 / 2 minutes, 59 m / 60 m, 23 h 59 m / 24 h, the turn of yesterday into a dated day, and 31 Dec vs. 1 Jan across years. They also cover the future clamp, the exact stamp, and each `relative_time_changes` case.

The other panels (HISTORY's `compact_time`, plan details, members) stay as they are in this change. They can switch to the helper later; this work only does QUEUE, as asked. The doc comment names them as the intended users.

## QUEUE (`renderer/channel_queue.rs`)

- `Queued` and `Finished` use `relative_time(parse_time(..), Local::now())`. A time that doesn't parse shows as it was sent, the way `compact_time` handles it now.
- While the tab draws, it collects the soonest `relative_time_changes` over the entries shown. It records `now + that` on the App with `set_channel_queue_time_due(Option<Instant>)`, plus each time fact's screen area and its exact stamp, through `set_channel_queue_times(Vec<(Rect, String)>)`, the same way it records the branch links.
- **Hover:** a new `HoverTarget::ChannelQueueTime(index)` comes from `hovered_side_panel` over a recorded time area. While it is set, that fact shows `exact_time` in place of the relative time. The pointer leaving restores the relative time.
- **Selection:** QUEUE is a document with no highlight, so hover is the only way in. Moving the keyboard through QUEUE times would need a new highlight in a list the brief kept highlight-free. The report says so.

## Keeping the times current (`app/redraw.rs`)

`App::tick` checks the recorded due instant while QUEUE is the side tab on screen. Once the instant passes, it sets `ticks.redraw = true` and clears the instant; the next draw records the next one. No redraw happens in between, so an idle tab redraws about once a minute at most while a time counts minutes, once an hour while it counts hours, and never once every time is a date.

## Tests in aura-ui-terminal

- The `renderer/tests/channel_queue.rs` tests that look for `local(QUEUED_AT)` now expect the dated form, since 2024 is an earlier year.
- A new test sends a queue whose entry was queued 90 seconds ago. QUEUE shows `1 minute ago`, and the due instant is recorded within 30 seconds of now.
- A new hover test checks that `exact_time` shows in the fact under the pointer and that the relative time comes back once the pointer leaves.
- A new tick test sets a due instant in the past, calls `tick`, and checks that `take_redraw` is true; a future instant gives false.

## Docs and shipping

The STYLEGUIDE's QUEUE paragraph gets a line about time formats. The fragment is `changelog.d/queue-relative-times-rus206.md`. fmt, clippy on the touched files, and tests for aura-ui-widgets and aura-ui-terminal run before shipping. Then main is merged in, the branch is pushed, a PR is opened and merged with `--match-head-commit`. RUS207 gets a message, because `channel_queue.rs` is shared with them.
