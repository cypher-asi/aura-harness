---
name: One fold motion for every collapsible
overview: 'List every collapsible in the desktop app and the terminal UI, then put all of them on one shared fold motion: a FoldMotion value in aura_ui::design with the existing 150 ms cubic ease-out. Record the collapsibles that still snap (PROJECTS'' project rows) or that only animate because a chevron happens to flip (BENCH) as fold controls, and add tests that check a sample of them animating both ways.'
created_at: 2026-12-04T18:01:38Z
author: 4c3f728473d1fac31cf7aabd1071e79195e813858b0352cef48677fa9cb57fe9
model: claude/claude-opus-5-5
machine: aura-rus375-4c3f
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: motion
  content: Add FoldMotion to aura_ui::design with mirror and duration unit tests
  status: pending
- id: desktop
  content: Move turn.rs Turn/Turning and chat/fold.rs Folding onto FoldMotion
  status: pending
- id: record
  content: Record PROJECTS project rows and BENCH badge arrows in fold_rows, with unit tests
  status: pending
- id: probe
  content: Probe LOG, graph, timeline, INBOX messages, BENCH; record any that fail
  status: pending
- id: tests
  content: Add fold_samples.rs desktop tests for converted collapsibles both ways
  status: pending
- id: docs
  content: Write COLLAPSIBLES.md index; update STYLEGUIDE.md and design-system.md
  status: pending
- id: ship
  content: Changelog fragment, fmt, clippy, tests, file-size check, git_ship
  status: pending
---

# One fold motion for every collapsible

List every collapsible in the desktop app and the terminal UI, then put all of them on one shared fold motion: a FoldMotion value in aura_ui::design with the existing 150 ms cubic ease-out. Record the collapsibles that still snap (PROJECTS' project rows) or that only animate because a chevron happens to flip (BENCH) as fold controls, and add tests that check a sample of them animating both ways.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Add FoldMotion to aura_ui::design with mirror and duration unit tests
- [ ] Move turn.rs Turn/Turning and chat/fold.rs Folding onto FoldMotion
- [ ] Record PROJECTS project rows and BENCH badge arrows in fold_rows, with unit tests
- [ ] Probe LOG, graph, timeline, INBOX messages, BENCH; record any that fail
- [ ] Add fold_samples.rs desktop tests for converted collapsibles both ways
- [ ] Write COLLAPSIBLES.md index; update STYLEGUIDE.md and design-system.md
- [ ] Changelog fragment, fmt, clippy, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Where things stand

Most of the work already exists. `aura_ui::design` defines the timing: `FOLD` is 150 ms and `fold_progress` is a cubic ease-out, and `docs/design-system.md` records both. Collapsibles report themselves as they draw (`aura-ui-terminal` `app/fold_controls.rs`). This covers every foldable `ListHeading`, every item row whose icon is the fold chevron in a list drawn through `Body::draw_rows`, and the drawer headers (`list_drawer::Header::draw`). On a click that changes a control's `FoldExtent`, the desktop (`shell/pointer/turn.rs`, `shell/pointer/fold/`, `paint/fold.rs`) moves the rows. If no control is recorded, a chevron that flips on the clicked row starts the same motion. The native chat's step groups and blocks fold on their own in `chat/fold.rs`, using the same tokens.

That leaves three gaps:

- **No shared motion value.** Three places each store a `started: Instant` and repeat the same math (`eased(now - started)` and the `< TURN` check): `Turn` and `Turning::fold` in `turn.rs`, and `Folding` in `chat/fold.rs`. That shares the timing but not the mechanism.
- **PROJECTS' project rows snap.** Clicking a project folds or opens it (`click_agent_row`, `toggle_project`), but its icon is `Icon::Folder` or `FolderOpen`, not a chevron. `fold_rows` doesn't record it, no arrow flips, and the rows under it jump.
- **Some folds work only through the fallback.** These collapsibles move only because a chevron happens to flip on the clicked row, and none of them has a test: BENCH (its arrow is a `▸`/`▾` badge after the name), the LOG tab's rows, the run graph, the flow timeline and INBOX's thread messages.

## Decisions

- **One mechanism.** It is a new `FoldMotion` type in `aura_ui::design`, next to `FOLD` and `fold_progress`. It holds the start instant and offers `starting(now)`, `progress(now)`, `running(now)` and `between(from, to, now)`. Opening and closing both use it, so they share the same length and curve. The style guide's timing stays the existing one: 150 ms, cubic ease-out.
- **The terminal UI shares the recording code but switches at once.** It has no sub-cell motion. The index says this rather than adding an animation the terminal can't draw.
- **Keyboard and context-menu folds still switch at once.** This covers `Ctrl+O`, Space and Enter in lists, and the menu's Collapse/Expand. The design system already says "a fold done from the keyboard switches at once". A menu fold would start from a frame that still has the menu painted over the rows, so it would ghost the menu. The index lists it as a follow-up.
- **Some things that change size are not folds and stay out of scope:**
  - The flow canvas's cards fold by laying out a 2D graph again.
  - Panel maximize/restore and `/expand` switch the layout.
  - The hamburger's side-column slide moves sideways. It already uses `TAB_SWIPE` (150 ms, the same cubic ease-out).
  - Settings, Profile and Home have no collapsibles.
- **The index goes next to the style guide** at `repos/aura-harness/crates/ui/aura-ui-terminal/COLLAPSIBLES.md`, linked from `STYLEGUIDE.md` and `docs/design-system.md`.

## Step 1: the shared motion

Add `FoldMotion` to `crates/ui/aura-ui/src/design.rs` (about 40 lines plus tests; the file is at 195). Its unit tests check two things. First, `between(0, 1)` and `between(1, 0)` mirror each other at every sample, so opening and closing use the same curve. Second, `running` ends exactly at `FOLD` in both directions.

Then move the desktop onto it:

- In `shell/pointer/turn.rs`, `Turn` holds a `FoldMotion` in place of `started`, and `degrees` becomes `motion.between(from, to, now)`. `Turning::fold` becomes `Option<(ListFold, FoldMotion)>`. `list()` and the expiry in `turn_chevrons` use `progress` and `running`. Add a `#[cfg(test)] fn motion(&self) -> Option<FoldMotion>` on `Turning` so tests can see which motion is running.
- In `chat/fold.rs`, `Folding` holds a `FoldMotion`, and `along`, `running`, `height` and `degrees` read it. Only the timing code changes; the hit and paint code stays as it is, because RUS366 is working on the header click there.
- Import `FoldMotion` from `aura_ui::design` directly in those two files. `paint/mod.rs` has 498 lines, so its re-export line must not grow. Keep the `TURN` and `eased` aliases in `paint/fold.rs`, because tests use them.

## Step 2: record the collapsibles that still snap

In `crates/ui/aura-ui-terminal/src/view.rs`, extend `fold_rows` so that an item counts as a collapsible in two more cases:

- a heading item (`item.heading`) whose icon is `Icon::FolderOpen` (open) or `Icon::Folder` (folded), in either face. These are PROJECTS' project rows. An empty project reads as folded and never changes extent, so it never moves.
- an item whose badge text, trimmed, is `▸` or `▾`. This is BENCH's arrow after the name.

Use small private helpers next to `fold_rows` (the file is at 415 lines). Add unit tests in `view/tests.rs` for both cases and for a plain folder icon on a row that isn't a heading, which must not be recorded.

## Step 3: check the fallback paths

Using the `fold_at` and `assert_smooth` harness from `shell/pointer/tests/fold_motion.rs`, check that these fold and open smoothly:

- the LOG tab's rows
- the run graph
- the flow timeline
- an INBOX thread message
- a BENCH row

Any that fails gets recorded from its renderer with `App::note_fold_control`, as `list_drawer` does: the row, its label and its open flag. Whatever passes is kept as a regression test.

## Step 4: tests through the shared mechanism

Add `shell/pointer/tests/fold_samples.rs` (registered in `tests/mod.rs`). Make `fold_at`, `pane_area` and `label_cell` in `fold_motion.rs` `pub(super)` so the new module can reuse them. For each sample, fold, then open again, and assert:

- the painted rows are smooth (`assert_smooth`)
- `turning.motion()` is `Some` a third of the way through and `None` once `FOLD` has passed
- the clicked row has a `FoldControl` whose extent flipped

The samples are:

- a PROJECTS project row (the conversion). Seed projects as `router/tests/projects.rs` and `list_folds.rs` do.
- a CHANNELS group heading in the left panel
- a TASKS or HISTORY day heading in the right panel
- a BENCH row, if the stage can seed a benchmark with agents. Otherwise its unit test from step 2 stands.

In `chat/fold/tests.rs`, add a check that a native chat group's opening and closing both stop exactly at `FOLD`.

## Step 5: index, style guide, changelog

- Write `COLLAPSIBLES.md` as a table: area, collapsible, file, how it's recorded (heading, chevron item, folder item, badge, drawer, native chat block, chevron fallback), whether it animated before, and whether the terminal UI shares the code. It covers:
  - the right panel: INFO, MEMBERS, QUEUE, TASKS, HISTORY, REPO, SANDBOX, INBOX
  - the chat column: the to-do drawer, the queue panel, the chat lists, native chat groups, blocks and boot consoles, LOG, the graph, the timeline
  - the left panel: CHANNELS groups, PROJECTS projects and agents, ARCHIVE days and agents, BENCH
  - settings (none)
  - the exclusions under Decisions
- Add one line to `STYLEGUIDE.md` that names the fold motion, 150 ms with a cubic ease-out, opening and closing alike, and links to the index.
- In `docs/design-system.md`, update the Fold motion paragraph and the `FOLD` row to mention `FoldMotion`, the new recorded rows and the index.
- Add the changelog fragment in `repos/aura-harness/changelog.d/<branch-suffix>.md` under a Changed heading.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

No dependency changes, so hakari isn't needed. Then `git_ship`. If the queue reports conflicts with RUS366 (chat header clicks), RUS367 (drawer heights) or RUS365 (chat gaps), keep both sides.

## What could go wrong

- Recording project rows gives them full-row hit areas. That's correct: a click anywhere on a project row folds it, and a click that changes no extent starts nothing.
- If a probe in step 3 finds a fallback path that doesn't move, the fix adds a recorder to that renderer. That's more files, but it's the same pattern as `list_drawer`.
