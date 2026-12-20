---
name: Cloud icon on merge queue hover card
overview: Record on each queue entry whether its shipper ran on a cloud machine when it shipped, send that to the UI, and draw the MEMBERS list's cloud mark after the code on the hover card's Owner row.
created_at: 2026-12-20T10:17:24Z
author: 1dea92dc243d17a0a13cf9a85fab236de934c1955cfef5e56ee31b975f73a20c
model: claude/claude-fable-5-2
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-9
todos:
- id: record
  content: Add ShippedFrom to the queue's Origin, keep it on duplicate and mirror, accept it in aura-api's wire copy
  status: pending
- id: ship
  content: Record where the member ran in admission, map it into MergeEntryView
  status: pending
- id: card
  content: Draw the cloud mark on the card's Owner row, with tests
  status: pending
- id: ship-it
  content: Changelog fragments, size check, ship through the merge queue and watch it land
  status: pending
---

# Cloud icon on merge queue hover card

Record on each queue entry whether its shipper ran on a cloud machine when it shipped, send that to the UI, and draw the MEMBERS list's cloud mark after the code on the hover card's Owner row.

## Todos

- [ ] Add ShippedFrom to the queue's Origin, keep it on duplicate and mirror, accept it in aura-api's wire copy
- [ ] Record where the member ran in admission, map it into MergeEntryView
- [ ] Draw the cloud mark on the card's Owner row, with tests
- [ ] Changelog fragments, size check, ship through the merge queue and watch it land

<!-- end of generated header: edit below -->

## What is there today

The hover card is laid out in `crates/ui/aura-ui-terminal/src/renderer/channel_queue/card.rs` from a `MergeEntryView` (`aura-ui`), which the app builds in `aura-app/src/event_loop/factory/view.rs` from the queue's `MergeEntry`. The entry's `Origin` names the agent, its code and channel, but not where it ran. The MEMBERS list's cloud is `PlacementView::Cloud.mark(app.host_icons())`.

## Record at ship time

- `aura-exec-merge-queue` gets `ShippedFrom { Local, Cloud }` (new file `shipped_from.rs`) and `Origin.shipped_from: Option<ShippedFrom>`, defaulted and skipped when `None`, so old entries read as "no record".
- `QueueService::take` (`factory/service/admission.rs`) reads `CloudHub::is_placed(agent)` before it brings the branch home and `admit` writes it into the request's origin. Only the member's own ship records it: the PR scan and the runner's origin fill learn of a push later, so they leave it unset rather than guess.
- A ship that duplicates an entry already found on the remote, and the hub's mirror of a runner that dropped the field, keep the hub's record (`state.rs`, `state/mirror.rs`).
- `aura-api`'s strict copy of the runner wire `Origin` (`deny_unknown_fields`) accepts the new field, so that relay would not refuse a new hub's enqueue.

## Show it

- `MergeEntryView.shipped_from: Option<PlacementView>`, set in `entry_view`.
- `MergeCard` gets `host_icons`; the Owner fact line ends with a space and the cloud mark in `muted` when `shipped_from` is cloud, and the code is cut to leave room for it.

## Decisions

- The Todos row's code is not marked: it names who did the todo, which may not be the shipper, and the record is the shipper's.
- The cloud is `muted`, the colour of an idle member's cloud in MEMBERS: it is a fact of the past, not live activity.
- Entries from the scan of GitHub's PRs show no icon.

## Checks

This machine has no `cargo`, so nothing is compiled or run here; the merge queue runs fmt, clippy and the tests. Tests added: the card (cloud, local, no record, narrow width), the view mapping, serde of an old entry, the duplicate and mirror keeps, and the local default at admission.
