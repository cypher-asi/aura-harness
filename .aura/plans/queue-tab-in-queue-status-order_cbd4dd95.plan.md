---
name: QUEUE tab in queue_status order
overview: The QUEUE tab and queue_status read the same hub queue, but the tab lists entries in the order they were queued while queue_status lists the most recently changed first. So an entry queued long ago that the cloud runner is testing or just landed ends up below every entry queued after it. Sort the tab's entries by when each last changed, and group them under that day, so the tab shows what queue_status shows.
created_at: 2026-12-04T00:55:42Z
author: 836deaeaad4d73269ddefe1914908cc15b1fa68476d4b5b5c41cdce4241c43c4
model: claude/claude-opus-5-5
machine: aura-rus304-836d
todos:
- id: entry-changed-at
  content: Add MergeEntry::changed_at() and use it in coordinator_view/queue.rs
  status: pending
- id: view-field
  content: Add changed_at to MergeEntryView (serde default) and fill it in queue_view
  status: pending
- id: view-order
  content: Sort queue_view entries newest-changed first, with a failing-first test
  status: pending
- id: ui-days
  content: Group QUEUE rows by changed day in queue_rows.rs, with a test and doc updates
  status: pending
- id: verify
  content: Run the crates' tests, clippy and fmt; fix tests that assumed queue order
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# QUEUE tab in queue_status order

The QUEUE tab and queue_status read the same hub queue, but the tab lists entries in the order they were queued while queue_status lists the most recently changed first. So an entry queued long ago that the cloud runner is testing or just landed ends up below every entry queued after it. Sort the tab's entries by when each last changed, and group them under that day, so the tab shows what queue_status shows.

## Todos

- [ ] Add MergeEntry::changed_at() and use it in coordinator_view/queue.rs
- [ ] Add changed_at to MergeEntryView (serde default) and fill it in queue_view
- [ ] Sort queue_view entries newest-changed first, with a failing-first test
- [ ] Group QUEUE rows by changed day in queue_rows.rs, with a test and doc updates
- [ ] Run the crates' tests, clippy and fmt; fix tests that assumed queue order
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## What the tab reads, compared with queue_status

Both read the same object, the hub's `MergeQueue` for the repo. The cloud runner's state gets into it through `MergeQueue::mirror`, which announces `QueueEvent::Changed`. In `factory/service.rs`, `watch` calls `publish` on every event, and `publish` sends `SetMergeQueue` to every channel on the repo. So the tab does refresh, and q830 (now on main as 7bacb0a3) adds a live feed that makes it refresh faster.

- `queue_status` (`coordinator_view/queue.rs`) reads `page(200)` and **sorts by when each entry last changed** (`changed_at`: updated, else finished, else started, else queued), newest first.
- The tab (`factory/pages.rs`, then `factory/view.rs` `queue_view`) reads `page(100)` and lists entries **by their place in the queue file, reversed**, which is the order they were queued. The UI (`aura-ui-terminal` `queue_rows.rs`) groups them under the day each was **queued**.

q830 through q833 were queued well before q855 through q858 and waited behind them. In the tab they sat below q855–q858 and below every entry queued between them, most of which were cancelled or superseded. Each entry is 4 rows tall, so the entry under test and the runner's fresh landings were off screen under a run of dead entries. That matches the report: the top of the tab showed only the newest-queued entries and older cancelled ones. queue_status put q830 testing and the q831–q833 landings first.

## Does q830 cover it?

Only partly. q830 adds `IN FLIGHT`, pinned under the list, with a bar for every waiting or running merge, so the entry under test now shows even when the list buries it. The list order doesn't change, so the runner's landings and failures are still buried under entries queued later. The fix below builds on q830 and doesn't touch its files beyond what it shares.

## The fix

Order the tab the way queue_status does, and group by the same time.

- In `aura-exec-merge-queue` `entry.rs`, add `MergeEntry::changed_at()`: updated, else finished, else started, else queued, with a short doc. Replace the private `changed_at` in `coordinator_view/queue.rs` with it, so the tab and the tool can't drift apart.
- In `aura-ui` `views/merge_queue.rs`, add `changed_at: Option<String>` to `MergeEntryView`, RFC 3339, with `#[serde(default, skip_serializing_if = "Option::is_none")]` so older views still read.
- In `factory/view.rs` `queue_view`, fill `changed_at`. After the reversed list is built, stable-sort the views by changed time, newest first. Ties keep the newest place first. Overlaps and waits are matched by id, so they are unaffected.
- In `aura-ui-terminal` `app/apps/channels/queue_rows.rs`, `channel_queue_days` takes each entry's day from `changed_at`, falling back to `queued_at`. Update the doc comments there and in `apps/channels/queue.rs` from "the day it was queued" to "the day it last changed".

Default chosen: waiting entries are also ordered by last change, not by place in line. Each one's place in line is still on its `waiting` line, and `IN FLIGHT` lists them in line order.

## Tests (each fails without the fix)

- `factory/view.rs`: q1 (aura/a) is queued first, q2 (aura/b) after it, q2 is cancelled, then q1 is claimed (running). `queue_view` lists q1 first. A second case lands q1 after q2 failed and expects q1 first as well. Without the fix, q2 is first.
- `queue_rows.rs`: an entry queued on one day and finished on the next gets the later day's heading. A view without `changed_at` still falls back to `queued_at`.
- Run `cargo test -p aura-app event_loop::factory`, `cargo test -p aura-ui-terminal channel_queue`, `cargo test -p aura-exec-merge-queue` and `cargo test -p aura-ui`, then `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt`, from `repos/aura-harness`. Fix any existing test that assumed queue order, for example the `tests/channel_queue_*.rs` and renderer queue tests, if one does.

## Shipping

Work on the current branch `aura/queue-tab-out-of-step-with-the-queue-rus304`, which is main at 7bacb0a3 and already includes q830. Write the changelog entry at `repos/aura-harness/changelog.d/queue-tab-out-of-step-with-the-queue-rus304.md`, then `git_ship`. The report to COO2 should say that the user's app needs a rebuild and restart to see the change.
