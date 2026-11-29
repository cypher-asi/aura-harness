---
name: QUEUE entries as MEMBERS-style rows
overview: Rework a channel's QUEUE tab from a document into a list of four-line items drawn like MEMBERS. Line 1 is a status dot, the title in list_primary and the agent's code as an agent link; the muted lines below give the branch link, the state with its timing, and the reason or PR. Hover and selection cover all four lines, the keys move by entry, and Enter opens the full detail as a document. Actions, the hold, relative times, paging and the found-on-GitHub marker are kept, and the desktop row height goes through list_items. Shipped on a new branch with git_ship.
created_at: 2026-11-29T09:38:21Z
author: 6d00d1a1b2ac94f72d6344359aa941e8438c07275f6a08083424c82b71a03a31
model: claude/claude-opus-5-5
machine: aura-rus206-6d00
todos:
- id: coord
  content: Tell RUS207 the action links move into the entry; confirm RUS200's list_drawer stays untouched
  status: pending
- id: data
  content: MergeEntryView.started_at (serde default) filled in aura-app view.rs; test
  status: pending
- id: state
  content: 'Split channel_queue into a module; QUEUE app state: selection, detail view, keys, wheel via WheelViews'
  status: pending
- id: rows
  content: 'Four-line rows: dot, list_primary title, agent link code, branch link, state+timing, reason/PR; hover+selection fill; list_items band'
  status: pending
- id: actions
  content: Actions on the entry (links on line 1 when lit, r/x/u keys); hold line; paging on last entry; Enter detail document
  status: pending
- id: tests
  content: 'Tests: states, hover/selection, links, actions, detail, paging, times, desktop band; rewrite old QUEUE tests'
  status: pending
- id: ship
  content: STYLEGUIDE, changelog, fmt/clippy/size/tests, git_ship, report
  status: pending
---

# QUEUE entries as MEMBERS-style rows

Rework a channel's QUEUE tab from a document into a list of four-line items drawn like MEMBERS. Line 1 is a status dot, the title in list_primary and the agent's code as an agent link; the muted lines below give the branch link, the state with its timing, and the reason or PR. Hover and selection cover all four lines, the keys move by entry, and Enter opens the full detail as a document. Actions, the hold, relative times, paging and the found-on-GitHub marker are kept, and the desktop row height goes through list_items. Shipped on a new branch with git_ship.

## Todos

- [ ] Tell RUS207 the action links move into the entry; confirm RUS200's list_drawer stays untouched
- [ ] MergeEntryView.started_at (serde default) filled in aura-app view.rs; test
- [ ] Split channel_queue into a module; QUEUE app state: selection, detail view, keys, wheel via WheelViews
- [ ] Four-line rows: dot, list_primary title, agent link code, branch link, state+timing, reason/PR; hover+selection fill; list_items band
- [ ] Actions on the entry (links on line 1 when lit, r/x/u keys); hold line; paging on last entry; Enter detail document
- [ ] Tests: states, hover/selection, links, actions, detail, paging, times, desktop band; rewrite old QUEUE tests
- [ ] STYLEGUIDE, changelog, fmt/clippy/size/tests, git_ship, report

<!-- end of generated header: edit below -->

## Today

QUEUE (`renderer/channel_queue.rs`, 477 lines) is an `Info` document of sections that only scrolls (`InfoScroll`, no highlight).

- **Each entry** is drawn as:
  - a marked section: dot, state and sha;
  - the branch link;
  - the failing tests and their output;
  - facts: Agent (an agent link since #244), Found, Queued, Finished, Attempts, Merged, PR, Overlaps and the detail;
  - RUS207's action links (#236), one per line.
- **Above the entries:** a `MERGES INTO` header, the BROKEN section and the hold line.
- **At the end:** a note counting older merges. Scrolling to the end asks for the next page (`queue_end_reached`, #80).
- **Hit areas:** links and times are recorded per line (`set_channel_queue_marks`). The click goes through `click_channel_queue`: an agent link opens the agent, an `aura-queue:` link sends a `QueueAction`, anything else opens a web page.
- **View data:** `MergeEntryView` has no start time, no PR title and no batch.

## The new rows

Every entry is one list item of **`QUEUE_ROWS = 4`** lines. One fixed height keeps scroll, hit testing (`offset / 4`), paging and the desktop pitch the same as MEMBERS and BENCH.

```text
 ●  queue-agent-links-rus206              RUS206
    aura/queue-agent-links-rus206
    testing in batch of 3 · 2 min
    PR #244 · on GitHub
 ●  fix-parser-rus201                     RUS201
    aura/fix-parser-rus201
    failed 5 min ago · attempt 2
    parser::escapes failed: left == right…
```

- **Line 1** is a `list_row` laid out like MEMBERS.
  - **Status dot,** a shared `StatusDot`, in the icon column:
    - queued: `Waiting`;
    - testing (a running entry alone): `Busy`;
    - batched (running alongside other running entries): `Busy`, with "in batch of N" on line 3;
    - landed: `Ok`;
    - failed: `Failed`;
    - parked: `Off`, the hollow dot.
  - **Title,** in `list_primary`. The view has no PR title, so the title is the branch's last segment (`queue-agent-links-rus206`). A `title` field can fill it later, once the hub reads PR titles.
  - **Right end:** the agent's code, as #244's agent link: underlined in the accent with its tip on hover, a click opens the agent. It stays plain when the agent can't be opened.
- **Lines 2 to 4** are muted `detail_row`s under the title:
  - **Line 2:** the branch, a GitHub link as today. It is plain when the repo isn't on GitHub.
  - **Line 3:** the state and its timing, through `relative_time` (#141):
    - "queued 3 min ago", or "parked · queued 3 min ago";
    - "testing · 2 min" or "testing in batch of 3 · 2 min";
    - "landed 5 min ago · merge b9905703";
    - "failed 5 min ago · attempt 2".
  - **Line 4:**
    - on a failure or a park, the reason, one line cut with `…`: the first failing test, else the detail;
    - otherwise `PR #12`, as the PR link, joined by `on GitHub` for a found entry and `overlaps 2` when the entry has overlaps.
- **Hover and selection** fill all four lines, as MEMBERS fills its two.
  - **Keys:** ↑↓ move by entry, PgUp/PgDn by a page, Home/End. Enter opens the entry's full detail; Esc goes back.
  - **Wheel:** scrolls entries without moving the highlight, through `WheelViews`, with a new `WheelList::ChannelQueue` and its case in `wheel_every_list`.
- **Actions** (RUS207) move onto the entry as keys and links. On the highlighted or hovered entry, line 1's right end shows its actions as muted links before the code, e.g. `run next · cancel`. The keys `r` (requeue / run next), `x` (cancel) and `u` (unpark) do the same on the highlighted entry. The `QueueAction` events and URLs are unchanged.
- **Full detail:** Enter on an entry shows today's document for that entry alone, so nothing it shows is lost: the failing tests and their output, the overlaps, every time, the attempts. It is the side panel's own view, with a `← QUEUE` row that also goes back.
- **Above the list:** the header (`MERGES INTO main` and the repo), BROKEN and the hold line stay as single lines, drawn as today before the list.
- **Below the list:** the "older merges" note, with the end-of-list paging trigger now on the last entry.

## Data the view needs

- **Start time:** add `MergeEntryView::started_at: Option<String>`, with `#[serde(default)]` so old views still read. `aura-app` `factory/view.rs` fills it from `entry.started_at`, with a test there.
- **Batch:** the number of entries running together comes from the view, as the count of `Running` entries. No new field.

## Rows on the desktop and centring

QUEUE's list area goes through `App::list_items(panel, rows, 4)` (#174). The desktop then draws each entry 4 rows plus the half-row gap, every line centred through #187's `RowPitch`. The terminal keeps four plain cells per entry. The header lines above the list stay on grid rows.

## Coordination

- **RUS207,** who owns the queue actions: before editing, I'll tell them their action links move from per-line links into the entry (line 1 links plus keys). Their tests in `renderer/tests/channel_queue_actions.rs` move to the new layout.
- **RUS200** owns `list_drawer`. I'll reuse its `ITEM_ROWS` style and `detail_row`. `list_drawer` itself draws two-line drawer items in the chat column with a header, which doesn't fit a scrolling side-panel list, so I won't change it.

## Files

The QUEUE rows get a module of their own, so nothing passes 500 lines:

- `renderer/channel_queue/mod.rs`: render entry, the list plus header;
- `renderer/channel_queue/rows.rs`: the four lines;
- `renderer/channel_queue/detail.rs`: today's document, for one entry;
- `channel_queue_agents.rs` moves in.

The state goes in `app/apps/channels/queue.rs`: selection, the open detail, keys, hit areas and the wheel.

## Tests

- **Each state:** queued, testing, batched, landed, failed and parked each show their dot (glyph and colour), the title in `list_primary`, and lines 2 to 4 muted with the right text. Long titles and reasons end in `…`.
- **Hover and selection:** each covers all four lines of an entry and nothing else. ↓ moves one entry. The wheel scrolls without moving the highlight (`wheel_every_list`).
- **Links:** a click on the branch opens GitHub, a click on the code opens the agent, an unopenable agent stays plain, and the PR link opens the PR.
- **Actions:** each action link sends its `QueueAction`, as do the `r`/`x`/`u` keys, and the hold line still holds and resumes.
- **Full detail:** Enter shows the failing tests and the excerpt, and Esc comes back.
- **Kept behaviour:** relative times stay due-driven, paging fires on the last entry, and "on GitHub" shows.
- **Desktop:** QUEUE records a band of 4-line items at the list pitch.
- **Existing QUEUE tests** are rewritten to the new layout: the no-bold rule, only dots coloured besides the hovered links, the BROKEN banner and failing-tests-first, now in the detail view.

## Shipping

- Update STYLEGUIDE.md's QUEUE paragraph and add the fragment `changelog.d/queue-rows-rus206.md`.
- Run fmt and clippy on the touched files, the size check, and tests for aura-ui-terminal, aura-ui-widgets, aura-ui, aura-app (view) and aura-desktop.
- Ship with `git_ship` from a new task branch, and report the PR and the merge commit.
