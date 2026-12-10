---
name: Fix the graph canvas pinned-hash test on main
overview: Bisect which merge changed the GRAPH canvas drawing pinned by graph_pinned.rs, then either fix the regression or re-pin the hash with the reason, and explain how the queue landed a red test.
created_at: 2026-12-10T05:48:43Z
author: d5d2434b50712e9dfe697f9cda1828ad5727e41bcbc7ad621dda7dbea2efd787
machine: local
todos:
- id: start
  content: git_start_task fix-graph-canvas-pinned-hash
  status: pending
- id: bisect
  content: First-parent bisect of graph_pinned in a /tmp worktree; name the merge and commit
  status: pending
- id: diff-quads
  content: Diff the canvas quads at the culprit and its parent; decide intended or regression
  status: pending
- id: fix
  content: Re-pin PINNED with a why-comment, or fix the drawing/test stage
  status: pending
- id: queue
  content: Find why the queue landed it red (selection, pre-ship reuse, batching) from queue-check.sh and run records
  status: pending
- id: changelog
  content: Add the harness changelog.d fragment
  status: pending
- id: checks
  content: fmt, clippy -p aura-desktop, test -p aura-desktop; checkpoint
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Fix the graph canvas pinned-hash test on main

Bisect which merge changed the GRAPH canvas drawing pinned by graph_pinned.rs, then either fix the regression or re-pin the hash with the reason, and explain how the queue landed a red test.

## Todos

- [ ] git_start_task fix-graph-canvas-pinned-hash
- [ ] First-parent bisect of graph_pinned in a /tmp worktree; name the merge and commit
- [ ] Diff the canvas quads at the culprit and its parent; decide intended or regression
- [ ] Re-pin PINNED with a why-comment, or fix the drawing/test stage
- [ ] Find why the queue landed it red (selection, pre-ship reuse, batching) from queue-check.sh and run records
- [ ] Add the harness changelog.d fragment
- [ ] fmt, clippy -p aura-desktop, test -p aura-desktop; checkpoint
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What is failing

On main (c31844403), `cargo test -p aura-desktop --lib graph_pinned` fails: the hash of the GRAPH canvas quads is `6051664038093430579` where `PINNED` in `repos/aura-harness/crates/surface/aura-desktop/src/shell/snapshot/graph_pinned.rs` says `18422789586050612263`. I ran the whole `aura-desktop` lib suite: this is the only failure (1062 pass), so the chat, tab bar and viewer goldens all still match. That suggests something specific to the graph canvas changed, not the window as a whole.

The test file itself was last touched on Dec 5 (4d2dace2f, the SWARM tab), so the hash moved under it. The suspects since then that touch `aura-desktop` or the canvas:

- 623c52e0b (RUS772, Dec 9, q1498): the Aura theme from the style guide. It changes surface, selection and text colours and remaps the desktop and terminal palettes through `zui::kit::aura`. The graph canvas takes its colours from `tui_theme` and `palette`, which this rewires, so it is the likeliest cause, and an intended one.
- 45b10389c (RUS799, Dec 9, q1523): the phone view under 670 logical px. It changes `Shell::frame` (returns the phone frame early) and `shell/refresh.rs`, the file `canvas_of` lives in. If the test stage's window counts as narrow, the canvas would be laid out differently.
- 867be8946 (RUS801, Dec 9, q1528): terminal waking and dev opt-level 2; it doesn't touch canvas drawing, but opt-level can change float rounding, so it stays on the list.

## Step 1: Bisect, don't guess

Plan mode can't check anything out, so the bisect is the first build step. In a scratch worktree outside the checkout (`git worktree add /tmp/graph-bisect c31844403`), run `git bisect start --first-parent c31844403 9819abd50` (9819abd50 is the Dec 4 merge after which the test was last edited and should pass; confirm it passes first, and walk back if not). `git bisect run` a script that runs `cargo test -p aura-desktop --lib graph_pinned` in `repos/aura-harness`, with `CARGO_TARGET_DIR` pointing at the checkout's target so builds are incremental, and exits 125 when the build itself fails. `--first-parent` lands on a queue merge (qNNNN); then look at that merge's entry commits to name the one that moved the drawing. Remove the scratch worktree afterwards.

## Step 2: Decide intended or regression

Read the culprit's diff against what the canvas draws. To see what changed rather than only that the hash did, temporarily dump the quads of the first state (rect, colour, fill) at the culprit and its parent and diff the two lists.

- If only colours changed and they follow the new theme (the 623c52e0b case), the change is intended: set `PINNED` to the new value and extend the doc comments on `PINNED` and the module to say the hash was re-taken after the Aura theme changed the canvas colours, naming the commit, and that geometry was unchanged.
- If geometry changed because of something unrelated to how the graph should look (for example the phone view triggering in the test stage, or a layout width change), it is a regression or a test-setup drift. A real regression gets fixed in the drawing code, with the pinned hash left as is. A test stage that is now laid out differently for reasons that are not about the graph (like the existing `PaneSplits` right-column fix in the test) gets the same treatment as that fix: restore the stage in the test, with a comment, so the hash still compares the drawing.

## Step 3: Why the queue let it land

Work out from `.aura/queue-check.sh` and the queue's run record for the culprit's qNNNN (the hub's queue history, or the PR's comment) which of these happened:

- The crate selection skipped `aura-desktop`: `harness_selection` only picks crates whose folders changed plus their reverse dependencies inside the harness workspace. A change only under `repos/zui` (a separate workspace) would run zui's checks, not the harness's, even though the desktop paints through zui. Check whether `aura-desktop` depends on `repos/zui` by path and whether the culprit's merge changed harness files.
- The pre-ship pass was reused: since 144bcebc5 ("don't check again what the pre-ship check just passed"), an entry whose pre-ship check passed against an older main lands without the queue re-running tests on the real merge, so two entries that each pass alone can land red together.
- Batching: q1522 and q1523 landed in the same minute, so check whether they were one batch and whether its test run covered `aura-desktop`.

Report the cause with evidence. Fixing the queue itself is out of scope unless the cause is a one-line selection bug; otherwise name the fix for COO2 to assign.

## Step 4: Check and ship

Add `repos/aura-harness/changelog.d/<branch-suffix>.md` with a `### ` title. Run `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop --all-targets -- -D warnings` and `cargo test -p aura-desktop --lib` in `repos/aura-harness`, commit and checkpoint along the way (this agent moves to a cloud machine after the turn), then `git_ship`.

## Decisions

- If the bisect lands on the theme change and only colours moved, re-pin rather than revert: the style guide's colours are what the app is meant to show now.
- The bisect runs in a temporary worktree under `/tmp`, never in the user's shared project folder.
