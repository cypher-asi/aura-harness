---
name: 'QUEUE list: newest queued first, one run order everywhere'
overview: Sort QUEUE's entries and day headings by queue time (newest first, higher id on a tie) instead of last change, so a batch split, retry, start or landing no longer reshuffles the list. Derive "waits behind", the IN FLIGHT place in line and "starts in" from one run-order function in the merge queue crate, so they always agree with the order the queue really runs.
created_at: 2026-12-04T19:25:19Z
author: 76495d0ac653fe6efd304df1c134128c8ee3b163c134a6d67b4a76c0115c0b31
model: claude/claude-opus-5-5
machine: aura-rus387-7649
todos:
- id: start
  content: git_start_task for the queue order work
  status: pending
- id: hub-sort
  content: EntryId::number and queue-time sort in factory/view.rs; update changed_at docs
  status: pending
- id: run-order
  content: run_order in waiting.rs; use it in waits, live_views (place + IN FLIGHT order) and starts_at
  status: pending
- id: term-sort
  content: 'Terminal: sort on set_merge_queue, days by queued_at, drop MergeEntryView::changed'
  status: pending
- id: tests
  content: 'Tests: run_order/waits/starts agree, split batch keeps view order, IN FLIGHT order, terminal order'
  status: pending
- id: docs
  content: STYLEGUIDE.md decision, design-system.md line, changelog fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, affected tests, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# QUEUE list: newest queued first, one run order everywhere

Sort QUEUE's entries and day headings by queue time (newest first, higher id on a tie) instead of last change, so a batch split, retry, start or landing no longer reshuffles the list. Derive "waits behind", the IN FLIGHT place in line and "starts in" from one run-order function in the merge queue crate, so they always agree with the order the queue really runs.

## Todos

- [ ] git_start_task for the queue order work
- [ ] EntryId::number and queue-time sort in factory/view.rs; update changed_at docs
- [ ] run_order in waiting.rs; use it in waits, live_views (place + IN FLIGHT order) and starts_at
- [ ] Terminal: sort on set_merge_queue, days by queued_at, drop MergeEntryView::changed
- [ ] Tests: run_order/waits/starts agree, split batch keeps view order, IN FLIGHT order, terminal order
- [ ] STYLEGUIDE.md decision, design-system.md line, changelog fragment
- [ ] fmt, clippy -D warnings, affected tests, check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why the order is mixed

The hub builds the QUEUE view in `aura-app/src/event_loop/factory/view.rs::queue_view`, sorted newest first by `MergeEntry::changed_at`, which is `updated_at`, else `finished_at`, else `started_at`, else `enqueued_at`. The terminal groups the days by the same time (`queue_rows.rs`, `entry.changed()`). Almost every step of an entry's life sets `updated_at`:
- `start`, when a batch claims the entry.
- `release`, when a failed batch is split or retried at a smaller size and the rest go back.
- `finish`, `recover` and pushes.

So when q1023, q1024 and q1025 came back out of a failed batch, they all got a fresh `updated_at` and jumped above newer entries. Entries that started or landed then jumped again. The order on screen was effectively the order of the last bookkeeping step, which matches neither the queue time nor the run order.

The run order itself is sound. The queue's stored entry list is the run order: `claim_batch` takes the oldest free entries in list order, `release` leaves them in place, and only `prioritize` (to the front) and `requeue` (to the end) move them. Three places derive "the line" from that list, though, and they disagree:
- `waiting.rs::waits` (the "waits behind" / "next, after" text) leaves out parked entries and entries held by a branch's failure backoff (throttled).
- `live.rs::live_views` (the IN FLIGHT `#N in line`) leaves out only parked entries.
- `estimate.rs::starts_at` ("starts in ~N min") also leaves out only parked entries.

A throttled entry therefore shifts IN FLIGHT's place numbers and "starts in" estimates against the "waits behind" text. IN FLIGHT also lists entries in stored order, so a parked entry sits between `#1` and `#2`.

## The fix

### List order: queue time, newest first

- Add `EntryId::number()` (the digits of `q1023`) in `aura-exec-merge-queue/src/entry.rs`.
- In `queue_view`, sort by `enqueued_at` newest first, then by the id's number, highest first, then by the id's text. Update the doc comments on `queue_view` and on `MergeEntry::changed_at`; the latter now says only `queue_status` lists by it.
- **Decision:** the coordinator's `queue_status` tool keeps listing by last change. Its `since` filter means "changed since", and the decision covers the panel only.
- On the terminal side, `set_merge_queue` sorts the entries of every view it receives by the same key: `queued_at` parsed with chrono, then the id's number. A hub on an older build (a cloud node) still shows a stable list, and the list's entry indexes stay valid because the sort happens once, on arrival.
- `queue_rows.rs` groups days by `queued_at`. `MergeEntryView::changed()` loses its last caller, so remove it and its test; the `changed_at` field stays on the wire.

### One run order for the text and IN FLIGHT

- Add `pub fn run_order(page, now) -> Vec<&MergeEntry>` to `aura-exec-merge-queue/src/waiting.rs` (re-exported). It returns the waiting entries the queue would claim, in claim order: queued, not parked, not throttled. That is the same rule `claim_batch` applies.
- `waits` takes "ahead" from that list. The output is the same, with one source for it.
- `live_views` takes `place` from that list. It also orders IN FLIGHT as running entries first (stored order), then the line in place order, then the held entries (parked or throttled).
- `starts_at` walks that list, so a throttled entry gets no estimate. IN FLIGHT then shows its "waits until …" note, the same text as its row.
- Update the docs of `MergeQueueView::live` and the IN FLIGHT module docs.

## Tests

- **Merge queue crate:** `run_order` follows claim order after a failed batch is released and after `prioritize`, and skips parked and throttled entries. With a throttled entry, `waits` and `starts_at` agree with `run_order`: the same entries in the same order.
- **aura-app `view.rs`:** a state where four entries are queued, the first three are claimed as a batch, the batch fails and is released (split), one lands and one fails. The view lists q4, q3, q2, q1 by queue time before and after each step. A tie on queue time puts the higher id first.
- **aura-app `live.rs`:** with a running entry, a parked one in the middle and a throttled one, IN FLIGHT's order is running, then `#1`, `#2`, then held. Its places match the "waits behind" text of `waits`, and its `starts` rise in the same order.
- **Terminal:** a view sent in a mixed order (as an old hub would send it) is listed newest queued first, and its day headings follow queue days. A re-sent view after a split, with new `changed_at`/`started_at` times, keeps the same order. Existing queue tests are adjusted where they relied on change order.

## Docs

Record the decision in the QUEUE section of `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (the doc that describes the panel) and in its day-headings bullet. Add a short line in `docs/design-system.md`. Add a changelog fragment under `changelog.d/`.

## Branch

Start a fresh branch from main with `git_start_task`. The right-click change is still in the merge queue and touches the same docs, so merge main when the queue warns of a conflict. The order changes are in different code (the hub's view, the merge queue crate, `queue_rows.rs`, `set_merge_queue`).
