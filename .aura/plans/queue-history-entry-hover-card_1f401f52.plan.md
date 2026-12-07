---
name: Queue/History entry hover card
overview: Hovering a merge's title in QUEUE or a landed merge in HISTORY underlines it and opens the standard hover card (the member card's frame) with the todos it delivered, its commits, and its PR, branch, owner, state, timings, merge commit, runner and failure.
created_at: 2026-12-07T18:42:14Z
author: 5fcbcaa7f9f7f8d5822415bbfae45d0448240193e8a89e873076aedd8c15f58a
model: claude/claude-opus-5-5
machine: aura-rus664-5fcb
todos:
- id: mq-data
  content: 'aura-exec-merge-queue: CommitLog/EntryCommit on MergeEntry, LinkedTodo on Origin, branch commit reading, record_commits, mirror keeps them; tests'
  status: pending
  phase: 'Phase 1: Data'
- id: app-data
  content: 'aura-app: record commits in the overlap scan, linked todos at admission from the inbox, send them in entry_view; tests'
  status: pending
  phase: 'Phase 1: Data'
- id: ui-view
  content: 'aura-ui: MergeEntryView commits/commit_count/todos and MergeEntryView::delivers; todo drawer uses it'
  status: pending
  phase: 'Phase 1: Data'
- id: hover
  content: Hover targets for the QUEUE title and HISTORY landed merge name, underline, row lit, click as row
  status: pending
  phase: 'Phase 2: UI'
- id: card
  content: 'Merge hover card: spot, lines, drawing in popups'
  status: pending
  phase: 'Phase 2: UI'
- id: tests
  content: Renderer tests and goldens for both hover states
  status: pending
  phase: 'Phase 3: Ship'
- id: ship
  content: fmt, clippy, tests, file size check, changelog, git_ship
  status: pending
  phase: 'Phase 3: Ship'
---

# Queue/History entry hover card

Hovering a merge's title in QUEUE or a landed merge in HISTORY underlines it and opens the standard hover card (the member card's frame) with the todos it delivered, its commits, and its PR, branch, owner, state, timings, merge commit, runner and failure.

## Todos

- [ ] aura-exec-merge-queue: CommitLog/EntryCommit on MergeEntry, LinkedTodo on Origin, branch commit reading, record_commits, mirror keeps them; tests
- [ ] aura-app: record commits in the overlap scan, linked todos at admission from the inbox, send them in entry_view; tests
- [ ] aura-ui: MergeEntryView commits/commit_count/todos and MergeEntryView::delivers; todo drawer uses it
- [ ] Hover targets for the QUEUE title and HISTORY landed merge name, underline, row lit, click as row
- [ ] Merge hover card: spot, lines, drawing in popups
- [ ] Renderer tests and goldens for both hover states
- [ ] fmt, clippy, tests, file size check, changelog, git_ship

<!-- end of generated header: edit below -->

## Data the card needs

The UI's `MergeEntryView` already has the PR, branch, owner, state, queued/started/finished times, merge commit, runner (`tested_on`) and failure. Two things are missing and are carried end to end, recorded once (no git or network on hover):

- **Commits.** When a push is queued the hub already fetches the branch and lists the files it changes (`overlap::changed_files`, called from `aura-app` `factory/overlap.rs::scan`). The same fetch now also reads the branch's own first-parent commits since it left the target (`git log --first-parent --format=%h%x1f%s base..head`), kept as `MergeEntry::commits: CommitLog { shown: Vec<EntryCommit { sha, subject }>, total }` (at most 10 shown). `QueueState::record_commits` / `MergeQueue::record_commits` store them for the head they were read from; the runner mirror keeps the hub's log when the runner's copy has none, as it does for files.
- **Linked todos.** At admission (`factory/service/admission.rs`) the hub reads, from its inbox, the requests the pushing agent owes that name a sender's todo (`Owed::todo`), and records them on the entry's `Origin::todos: Vec<LinkedTodo { list, id, text }>` (the sender's agent id, the todo id, and the assignment's subject as text). The mirror keeps ours when the runner's copy has none.

`aura-ui`'s `MergeEntryView` gains `commits: Vec<EntryCommitView>`, `commit_count: usize` and `todos: Vec<EntryTodoView>`, all `serde(default)` so older views still read. `MergeEntryView::delivers(&TodoProof)` (moved from the todo drawer's `shipped_with`) tells whether a todo was shipped with the entry's branch or landed as its merge commit.

## In the UI

On the card the todos come from the entry's linked todos, resolved against the HUDs the UI already holds (the sender's list gives the todo's current text and state), plus any todo in any held HUD whose proof `delivers` it; each shows its text and the member's code (the todo's assignee, else the entry's owner). Deduped by id.

- New hover targets `HoverTarget::ChannelQueueTitle(index)` (the title cells of an entry's first row) and `HoverTarget::ChannelHistoryMerge(row)` (the name of a landed merge on HISTORY). Both light the row like the row target, underline the title, and a click does what the row does (open the entry over the chat).
- `app/apps/channels/merge_card.rs` finds the hovered entry and where its row is (a `MergeCardSpot`, like `MemberCardSpot`); `renderer/merge_card.rs` builds the lines and draws them with `hover_card::draw`, placed left of the panel as the member card is; `popups.rs` adds it to the overlay so the desktop paints it as its own layer.

Card layout (data on the terminal face, prose on the content face):

```text
q1383 retry-completed-member-cleanup-rus655
● landed 2 minutes ago

Todos · 2
✓ Retry archive of finished members   RUS655
☐ Guide routine verification          RUS655

Commits · 12
39b3d424 Retry archive of finished members…
40144964 Keep untracked plan files distinct…
+10 more

PR       #844
Branch   aura/retry-completed-member-cleanup-rus655
Owner    RUS655
Queued   20 minutes ago
Tested   waited 4 min · ran 9 min
Landed   2 minutes ago
Merge    c9827ec7
Runner   aura-queue-8ca31cee
Reason   (failed only) first failing test or detail
```

## Coordination

RUS658 is changing the external links of the same rows; I asked which files. My row change is limited to `title_row` in `channel_queue/rows.rs` (underline) and `channel_history.rs::history_item` (`name_underlined`), and I pull main before shipping to resolve any overlap.

## Tests

Unit tests for the commit log parsing and recording, mirror keeping, the view mapping, `delivers`, the card lines (todos, commits with `+N more`, failure reason, durations), the hit-testing of both targets; renderer tests that hover the title in QUEUE and HISTORY and assert the underline and card, with `check_in` goldens in `popups` for both hover states.
