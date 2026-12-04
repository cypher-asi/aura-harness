---
name: 'DS rollout: info and side panel'
overview: 'Move every item in the design-system inventory''s "Info and side panel" section onto RUS277''s shared components and tokens: one-row day headings in QUEUE and HISTORY, shared fold chevrons, design-style section headings, Button for actions, and the REPO strip on the tabs component. Tests check alignment, the gray and that no blank row follows a section.'
created_at: 2026-12-03T08:10:29Z
author: d19f1455e0b88f7fa5f0529aa5540ba3c99f392dd15c44d677981583b37375f7
model: claude/claude-opus-5-5
machine: aura-rus289-d19f
todos:
- id: setup
  content: Merge origin/aura/consistent-ui-components-rus277 into the branch
  status: pending
- id: shared
  content: Add fold_chevron, Info::list_headings (+InfoDoc flag) and Button-drawn Info::buttons, with widget tests
  status: pending
- id: days
  content: Generic day-row line helpers in app/days.rs; one-row day_heading; update archive callers
  status: pending
- id: history
  content: HISTORY on variable row heights (app history/mod.rs, renderer channel_history.rs) and its tests
  status: pending
- id: members-inbox-memory
  content: MEMBERS chevrons, INBOX header chevron/indent, MEMORY back Button and icon token
  status: pending
- id: docs-panels
  content: POLICIES, process detail and HOST on list_headings; HOST buttons; record_panel decision
  status: pending
- id: repo
  content: REPO strip on the tabs component with token chevrons; changes header fold_chevron
  status: pending
- id: sandbox-tasks
  content: SANDBOX and TASKS chevrons via fold_chevron; task marks on tokens
  status: pending
- id: queue
  content: 'QUEUE last: one-row day headings, action links and back/hold/clear as Buttons, list_headings head/detail'
  status: pending
- id: design-tests
  content: Add renderer/tests/side_panel_design.rs for alignment, gray and no blank row
  status: pending
- id: doc-changelog
  content: Update docs/design-system.md decisions/inventory and add changelog.d entry
  status: pending
- id: verify-ship
  content: Merge origin/main, run fmt, clippy -D warnings, file-size check, tests; git_ship
  status: pending
---

# DS rollout: info and side panel

Move every item in the design-system inventory's "Info and side panel" section onto RUS277's shared components and tokens: one-row day headings in QUEUE and HISTORY, shared fold chevrons, design-style section headings, Button for actions, and the REPO strip on the tabs component. Tests check alignment, the gray and that no blank row follows a section.

## Todos

- [ ] Merge origin/aura/consistent-ui-components-rus277 into the branch
- [ ] Add fold_chevron, Info::list_headings (+InfoDoc flag) and Button-drawn Info::buttons, with widget tests
- [ ] Generic day-row line helpers in app/days.rs; one-row day_heading; update archive callers
- [ ] HISTORY on variable row heights (app history/mod.rs, renderer channel_history.rs) and its tests
- [ ] MEMBERS chevrons, INBOX header chevron/indent, MEMORY back Button and icon token
- [ ] POLICIES, process detail and HOST on list_headings; HOST buttons; record_panel decision
- [ ] REPO strip on the tabs component with token chevrons; changes header fold_chevron
- [ ] SANDBOX and TASKS chevrons via fold_chevron; task marks on tokens
- [ ] QUEUE last: one-row day headings, action links and back/hold/clear as Buttons, list_headings head/detail
- [ ] Add renderer/tests/side_panel_design.rs for alignment, gray and no blank row
- [ ] Update docs/design-system.md decisions/inventory and add changelog.d entry
- [ ] Merge origin/main, run fmt, clippy -D warnings, file-size check, tests; git_ship

<!-- end of generated header: edit below -->

## Where things stand

Neither RUS277's components branch (`origin/aura/consistent-ui-components-rus277`) nor RUS276's merge-queue live-progress branch has landed on main yet. My branch `aura/ds-rollout-info-and-side-panel-rus289` sits at main. So I start by merging RUS277's branch into mine. I do QUEUE last, and I merge `origin/main` in before shipping, so RUS276's change comes in if it has landed by then. RUS276 touches `channel_queue/rows.rs`, `detail.rs` and `timing.rs`. It does not touch `list.rs` or `app/apps/channels/queue_rows.rs`, so any conflicts stay small.

Paths below are under `repos/aura-harness/crates/ui/aura-ui-terminal/src/` unless they name another crate.

## Small additions to shared code

I keep RUS277's components as they are. I add three small things:

- **`fold_chevron(open, icons, theme) -> StatusIcon`** in `aura-ui-widgets/src/components/list_heading.rs`. This is today's private `chevron`, made public and re-exported from `components`. Item rows that fold (members, TASKS plans and rounds, REPO changes, sandbox folders) then draw the same chevron as `ListHeading`: `Icon::FoldOpen`/`FoldClosed`, in `design::icon_color`, as the hosted character when the front end draws icons. The desktop already turns both the sketched and the Carbon chevron (`aura-desktop/src/shapes/mod.rs`).
- **`Info::list_headings()`**, plus a matching `list_headings` field on `InfoDoc` so the desktop lays the document out the same way. With it on, `section` draws the heading style: the label in capitals, in `design::heading_text`, starting in the document's item column (`INDENT`, the column fact labels and items start in), with any note after it in muted. Neither `section` nor `marked_section` puts a blank row above itself. It's opt-in, so other documents (modals, record detail, benchmarks) don't change.
- **`Info::buttons`** draws each button as a `Button` (`ButtonContent::Label`, `ButtonSize::Small`, hover from the flag) instead of `[ label ]`. Its spots use `Button::width`. HOST is its only caller (I checked). The now-unused `button` style function goes.

Unit tests for all three go in `aura-ui-widgets` (`info/tests.rs`, `list_heading/tests.rs`). They cover the heading gray, that the label column matches the item column, no blank row before a later section, the Button text and hover fill, and the chevron glyph, both drawn and hosted.

## Day headings take one row (HISTORY, then QUEUE)

`renderer/day_heading.rs` becomes `day_heading(day, open, hovered)` with `HeadingGap::None`, so every list grouped by day uses one-row headings. Its callers update: `channel_history.rs`, `channel_queue/list.rs`, `channel_archive.rs`, plus a one-argument edit in the left panel's `renderer/agents/archive.rs`, which I'll name in the report. I leave `HeadingGap` itself alone.

Headings then take one row while items take two (HISTORY) or four (QUEUE). So the row-walking helpers in `queue_rows.rs` move into `app/days.rs` as generic functions over a `DayRow` list and an item height: `day_row_lines`, `line_of`, `row_at_line` and `rows_that_fit`. `DAY_HEADING_ROWS` gives way to `design::HEADING_ROWS`. Their table test moves with them, extended to two item heights. `queue_rows.rs` keeps thin `QUEUE_ROWS` wrappers, so `list.rs` hardly changes.

HISTORY (`app/apps/channels/history/mod.rs`, `renderer/channel_history.rs`):

- `HISTORY_ROWS` becomes its own constant (2, for items only).
- `sync_channel_history_scroll` takes the screen lines and counts rows with `rows_that_fit`, as QUEUE does.
- `channel_history_hit` uses `row_at_line`, and `channel_history_view` returns `line_of(scroll)`.
- The renderer walks rows by their lines and builds its `ScrollView` from `line_of`.
- `renderer/tests/channel_history.rs` and `channel_queue_days.rs` change from "a blank row under the heading" to "the item follows its heading directly". `app/tests/wheel_every_list` gets fixed wherever it assumed a two-row pitch.

## Chevrons, headings and buttons, panel by panel

- **MEMBERS** (`renderer/channel_side.rs`, `member_icon`): the hand-drawn `▸`/`▾` becomes `fold_chevron(!folded, app.host_icons(), theme)`. The fold hit test in `app/apps/channels/side.rs` goes by column, so it still works.
- **INBOX** (`renderer/inbox/mod.rs`): a thread view's message header draws its chevron as an `IconView` Small in `icon_color`, then `ICON_GAP`, then `from → to · time`. `BODY_INDENT` becomes `ICON_COLUMNS + ICON_GAP`, so the body sits under the names. Tests in `inbox/tests.rs` update.
- **MEMORY** (`renderer/memory.rs`): `← MEMORY` becomes a Small `Button` (`ButtonContent::Mark("←", Some("MEMORY"))`) that lights under the pointer. The `◆` takes `design::icon_color`.
- **PROCESSES** (`renderer/processes.rs`): the detail document uses `Info::list_headings()`, and its test expects the labels at the item column.
- **POLICIES** (`renderer/policies.rs`): `Info::list_headings()`. Its tests check the gray and that no blank row comes before STATUS, CAPABILITIES and the rest.
- **RECORD PANEL** (`renderer/record_panel.rs`): `fit_column`'s capitals are KERNEL's kind, what and group data columns, not headings, so they stay. The muted colors there that act as icon colors switch to the token. I'll record this decision in the doc.
- **HOST** (`renderer/host_tab.rs`): `Info::list_headings()` for its sections (this covers `host_links`' LINKS, which writes into the same `Info`). Its buttons become `Button`s through `Info::buttons`. The footer's placement switch is chrome with its own sweep animation, so I leave it and note that in the doc. If the file goes past 500 lines, its tests move to `host_tab/tests.rs`.
- **REPO** (`renderer/repo_tab/strip.rs`, `rows.rs`, `mod.rs`): the strip builds a `Tabs<RepoFilter>` from a `TabLayout` whose cells are the filters in the visible window, at their own widths and positions. It draws them with the tabs component's `draw_tabs` and stops borrowing `tab_style` directly. The `│` bar and the window logic stay. The `‹`/`›` overflow marks take `design::icon_color`; they stay those glyphs because there's no left-chevron `Icon`, and adding one would mean regenerating icon data (RUS277's decision). The changes header chevron becomes `fold_chevron` via a new `icons` field on `Look`.
- **SANDBOX** (`renderer/sandbox.rs`): folder chevrons use `fold_chevron` with `app.host_icons()`. Its tests update.
- **TASKS** (`renderer/tasks/mod.rs`, `mark.rs`): plan and round chevrons use `fold_chevron`. The module doc stops saying "first-tier capitals". The muted marks (`☐`, `⊘`) take `design::icon_color`. The `✓` stays a glyph, as the doc decides. `tasks/tests.rs` is at 500 lines, so new tests go elsewhere.

## QUEUE, done last

- The day headings are one row through the shared helpers (above).
- In `channel_queue/rows.rs`, the actions at the right end of the first row (`run next · cancel`) become Small `Button`s on the row's fill, lit under the pointer, with no ` · ` between them. Each link's recorded width is the button's width. The agent code stays a link.
- In `channel_queue/detail.rs`, `mod.rs` and `history.rs`, `← QUEUE`, "Queue again" and the other entry actions, Hold/Resume and "Clear the history" each become a Small `Button` on its own line. A shared helper adds it through `info.verbatim` and returns `info.line_count() - 1`. One leading blank (the item indent minus the button's padding) puts each label in the item column.
- `head_doc` and the detail use `Info::list_headings()`, and `head_doc` drops its blank line before the first day heading.
- `renderer/tests/channel_queue.rs` updates. If RUS276 has landed, `channel_queue_progress.rs` updates too.

## Tests that check the rules

A new `renderer/tests/side_panel_design.rs` (with a `mod` line in `renderer/tests/mod.rs`) renders HISTORY, QUEUE, MEMBERS with a folding member, TASKS, REPO and SANDBOX. It asserts three things:

- A heading's label starts in the same column as the item names under it (`NAME_COLUMN`), and chevrons sit in the icon column.
- Heading text is `list_secondary`, and chevrons are `icon_color`.
- The row after a heading, and the row after a section's last item, is never blank.

For hosted icons, it checks that chevrons come out as `Icon::FoldOpen.hosted()`.

## Docs, changelog, checks and shipping

- In `docs/design-system.md`, the "Info and side panel" inventory is marked done. A Decisions entry replaces the one that kept QUEUE and HISTORY's blank row. New entries cover: `Info::list_headings` and why document headings sit in the document's own item column rather than being `ListHeading` rows; `Info::buttons` as `Button`; `fold_chevron`; record columns staying in capitals; the REPO strip's variable cells on the tabs component and its `‹`/`›` glyphs; task marks as glyphs in token colors; and the footer switch left to chrome.
- A changelog entry goes in `repos/aura-harness/changelog.d/ds-rollout-info-and-side-panel-rus289.md`.
- Before shipping, from `repos/aura-harness`: `git fetch origin && git merge origin/main`, then `cargo fmt --all`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `bash scripts/check_file_size.sh` and `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`. The desktop is included because its snapshot and fold tests read these panels. Then `git_ship`.

## What could go wrong

- If RUS276 lands first, `rows.rs` and `detail.rs` will conflict. I resolve them keeping its progress rows, and watch `rows.rs` against the 500-line limit (462 now, plus 61 from RUS276). If needed, I split the action end into `rows/end.rs`.
- Desktop snapshot tests may read the old `[ label ]` buttons or blank rows. I update those expectations to the new layout and don't touch desktop code.
- Other rollout members may also edit `components/mod.rs` re-exports. That would be a one-line conflict, and the merge queue handles it.
