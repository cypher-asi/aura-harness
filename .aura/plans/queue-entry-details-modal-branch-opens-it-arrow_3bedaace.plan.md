---
name: 'QUEUE: entry details modal first, then list order'
overview: 'Two branches, in the order COO2 set last (assignment a12c6436014f): first the details modal, then the approved list order. In the modal, a click on an entry''s branch opens it centred with an X, and Esc closes it. An arrow button opens the PR, or else the branch on GitHub. A testing entry''s Live run opens the runner panel at its run. The list order then sorts newest queued first and uses one run order for "waits behind", IN FLIGHT and "starts in".'
created_at: 2026-12-04T19:35:27Z
updated_at: 2026-12-04T19:36:56Z
author: 76495d0ac653fe6efd304df1c134128c8ee3b163c134a6d67b4a76c0115c0b31
model: claude/claude-opus-5-5
machine: aura-rus387-7649
todos:
- id: start
  content: 'Phase 1: git_start_task for the details modal'
  status: pending
- id: icon
  content: Icon::Launch (Carbon launch, fallback ↗, hosted code point, icon tests)
  status: pending
- id: row
  content: 'Row 2: branch link opens the modal, arrow opens PR else branch, hidden with neither'
  status: pending
- id: dialog
  content: Dialog::MergeEntry state, keys, wheel, close; follow_queue_link opens it
  status: pending
- id: modal-doc
  content: modals/merge_entry.rs and channel_queue::modal_doc with all facts and buttons
  status: pending
- id: modal-links
  content: Links and drag selection inside the modal (modal_mouse)
  status: pending
- id: live-run
  content: Live run button calls open_merge_runner_at until RUS388 answers
  status: pending
- id: tests
  content: 'Terminal and desktop tests: branch click, arrow PR/branch/none, Esc/X, agent link, Live run'
  status: pending
- id: docs
  content: STYLEGUIDE, design-system, changelog fragment
  status: pending
- id: ship
  content: 'Modal: fmt, clippy -D warnings, affected tests, check_file_size.sh; git_ship'
  status: pending
- id: order-start
  content: 'Phase 2: git_start_task for the queue order work'
  status: pending
- id: order-hub
  content: 'Phase 2: EntryId::number and queue-time sort in factory/view.rs'
  status: pending
- id: order-run
  content: 'Phase 2: run_order used by waits, live_views and starts_at'
  status: pending
- id: order-term
  content: 'Phase 2: terminal sort on set_merge_queue, days by queued_at, drop changed()'
  status: pending
- id: order-tests
  content: 'Phase 2: tests for split batch, run order agreement, IN FLIGHT, terminal order'
  status: pending
- id: order-ship
  content: 'Phase 2: STYLEGUIDE (incl. queue_status choice), design-system, changelog; checks; git_ship'
  status: pending
---

# QUEUE: entry details modal first, then list order

Two branches, in the order COO2 set last (assignment a12c6436014f): first the details modal, then the approved list order. In the modal, a click on an entry's branch opens it centred with an X, and Esc closes it. An arrow button opens the PR, or else the branch on GitHub. A testing entry's Live run opens the runner panel at its run. The list order then sorts newest queued first and uses one run order for "waits behind", IN FLIGHT and "starts in".

## Todos

- [ ] Phase 1: git_start_task for the details modal
- [ ] Icon::Launch (Carbon launch, fallback ↗, hosted code point, icon tests)
- [ ] Row 2: branch link opens the modal, arrow opens PR else branch, hidden with neither
- [ ] Dialog::MergeEntry state, keys, wheel, close; follow_queue_link opens it
- [ ] modals/merge_entry.rs and channel_queue::modal_doc with all facts and buttons
- [ ] Links and drag selection inside the modal (modal_mouse)
- [ ] Live run button calls open_merge_runner_at until RUS388 answers
- [ ] Terminal and desktop tests: branch click, arrow PR/branch/none, Esc/X, agent link, Live run
- [ ] STYLEGUIDE, design-system, changelog fragment
- [ ] Modal: fmt, clippy -D warnings, affected tests, check_file_size.sh; git_ship
- [ ] Phase 2: git_start_task for the queue order work
- [ ] Phase 2: EntryId::number and queue-time sort in factory/view.rs
- [ ] Phase 2: run_order used by waits, live_views and starts_at
- [ ] Phase 2: terminal sort on set_merge_queue, days by queued_at, drop changed()
- [ ] Phase 2: tests for split batch, run order agreement, IN FLIGHT, terminal order
- [ ] Phase 2: STYLEGUIDE (incl. queue_status choice), design-system, changelog; checks; git_ship

<!-- end of generated header: edit below -->

## Order of work

COO2's last word (assignment a12c6436014f) puts the details modal first and the list order after it. That replaces assignment a6e0454bb24c, which had the reverse order. Each phase gets its own branch through `git_start_task` and goes to the merge queue with `git_ship`. COO2 hears about each to-do only once its own branch is in the queue.

- **Phase 1 (modal)** starts from main. If the right-click branch (`aura/queue-list-right-click-actions-agent-rus387`, queued at `a92d367`) hasn't landed yet, Phase 1 starts from that branch instead, because both change `rows.rs` and the QUEUE docs.
- **Phase 2 (list order)** starts once the modal branch is in the queue. It starts from main, or from the modal branch if that hasn't landed, so the QUEUE files don't conflict.

## Phase 1: Details modal

- **Dialog.** Add `Dialog::MergeEntry` and `ModalLayer::merge_entry: Option<EntryPanel>`. The modal keeps the channel and entry ids, so a new queue view keeps it on the same merge. Wire it into `Dialog::ALL`, `close_dialog`, the wheel and the keys: Esc closes it and the arrows scroll it, as for Help and Plan.
- **Renderer.** Add `modals/merge_entry.rs`, built like `modals/plan.rs`: `Modal::new("MERGE Q1023")`, `WIDE_WIDTH`, centred, `closable` (the X), and scrolling. Its body is `channel_queue::modal_doc`, made from the detail doc's facts so the two never drift. Every fact wraps:
  - the full branch, and the agent code as the agent link;
  - the state, id, queued, started and finished times, and the runner;
  - the PR number, merge commit, batch info, and what it waits behind;
  - for a failure: the reason, the failing tests and the excerpt;
  - a button line with the GitHub arrow, plus `Live run` for a running entry.
- **Links and selection.** The modal records its link areas when it draws. `modal_mouse` lights a link under the pointer and follows it on a click:
  - the agent link closes the modal and calls `open_agent_link`;
  - the arrow opens the page;
  - Live run opens the run.

  A drag in the body uses the app's screen selection and copies the way the chat does.
- **Live run.** As COO2 decided, the button closes the modal and calls `App::open_merge_runner_at(entry_id)`, which opens the runner panel at that run, until RUS388 answers. If RUS388 names another function, only that call changes. The modal links to the view and doesn't embed it.
- **Row 2.**
  - The branch keeps its link hover. Its link becomes `aura-queue-entry:<id>`, and `follow_queue_link` opens the modal for it.
  - A Small square `Icon::Launch` button at the row's right end opens the PR, else `branch_url`, and is hidden when there's neither. A narrow row drops it first. Its link key is `QueueLink::Entry(index, 3)`.
  - Add `Icon::Launch`: Carbon's `launch`, fallback `↗`, a hosted code point, and icon tests.
- **Unchanged.** A click elsewhere on the entry still opens the entry panel over the chat, and the right-click menu stays as built.
- **Tests.**
  - Terminal:
    - a branch click opens the modal with its facts;
    - Esc and the X close it;
    - the row's arrow opens the PR, opens the branch when there's no PR, and is absent when there's neither;
    - the modal's arrow and agent link work;
    - Live run opens the runner panel;
    - the branch no longer opens GitHub.
  - Desktop:
    - a branch click shows the modal;
    - the arrow opens the PR, and opens the branch page on a no-PR entry;
    - the X closes the modal.
- **Docs.** Record the QUEUE section of `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, add a line to `docs/design-system.md` (modals can hold links, and `Icon::Launch` is the external-link arrow), and add a changelog fragment.

## Phase 2: List order (approved plan)

This builds `.aura/plans/queue-list-newest-queued-first-one-run-order-eve_1e098a40.plan.md`.

**Why the list reshuffles today.** The list sorts by `changed_at`, and claiming, releasing, starting and finishing an entry all bump that time, so a split batch jumps to the top.

- **Hub sort.** Add `EntryId::number()`. `factory/view.rs::queue_view` sorts by `enqueued_at`, newest first. A tie goes to the higher id number, then to the id text.
- **One run order.** Add `run_order(page, now)` to `aura-exec-merge-queue/src/waiting.rs` and re-export it. It returns the queued entries that are neither parked nor throttled, in stored order, which is the rule `claim_batch` uses. Three places read it:
  - `waits` takes "ahead" from it.
  - `live_views` takes each entry's place from it, and orders IN FLIGHT as running entries, then the line by place, then held entries.
  - `starts_at` walks it, so a held entry gets its note and no estimate.
- **Client sort.** `set_merge_queue` sorts each view it receives by `queued_at` (parsed with chrono), then by the id number. The desktop shares the `App`, so it gets the same order. `queue_rows.rs` groups days by `queued_at`. Remove `MergeEntryView::changed()`.
- **Tests.**
  - `run_order` follows the claim order after a release and after `prioritize`, and skips parked and throttled entries.
  - `waits` and `starts_at` agree with `run_order`.
  - A split batch keeps the order q4, q3, q2, q1, and a tie puts the higher id first.
  - IN FLIGHT agrees with the waits text.
  - The terminal re-sorts a view sent out of order.
- **Docs.** Record the decision in the QUEUE section of `STYLEGUIDE.md`: the coordinator's `queue_status` stays sorted by last change, because its `since` filter means "changed since". Add a line to `docs/design-system.md` and a changelog fragment.
