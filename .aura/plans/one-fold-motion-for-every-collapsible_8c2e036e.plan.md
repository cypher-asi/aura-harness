---
name: One fold motion for every collapsible
overview: Collapsibles report their own open state from the shared components (ListHeading rows drawn through Body::draw_rows, and list_drawer::Header). The desktop's one fold animation starts from that state change instead of guessing from a chevron that flips. This gives archived members, the to-do drawer's minus/plus/maximize/more/less, the queue panel and every other header the motion ACTIVE already has.
created_at: 2026-12-04T15:27:56Z
author: e8c4a48142e7f1e432875977dd1369b8bcc40086a1d75632f713b5cf0d7d46b7
model: claude/claude-opus-5-5
machine: aura-rus353-e8c4
todos:
- id: branch
  content: git_start_task for the animated expand/collapse task
  status: pending
- id: measure
  content: Add pixel-motion fold helper and failing checks for ARCHIVED, to-do and queue drawer controls
  status: pending
- id: controls
  content: Add FoldControl/FoldExtent registry to aura-ui-terminal App, cleared per frame, exported
  status: pending
- id: record-lists
  content: Record foldable headings and fold-chevron items in Body::draw_rows (fold_state helper in list_heading.rs)
  status: pending
- id: record-drawers
  content: Add list_drawer Header::draw recording extent; use it in todo_drawer and queue_panel (incl. Show less)
  status: pending
- id: desktop-trigger
  content: Start ListFold from a pressed control's extent change in turn.rs; keep arrow fallback
  status: pending
- id: split-fold
  content: Split shell/pointer/fold.rs into fold/mod.rs + fold/align.rs under 500 lines
  status: pending
- id: prior-tops
  content: Morph from prior frame's row tops (was_tops) in paint/fold.rs; relax same_bands; unit tests
  status: pending
- id: tests
  content: Unit tests for controls/extents and desktop fold state for every listed collapsible
  status: pending
- id: docs
  content: Update design-system.md fold motion, module docs, changelog.d entry
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, tests for touched crates, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report queue entry id plus animated places
  status: pending
---

# One fold motion for every collapsible

Collapsibles report their own open state from the shared components (ListHeading rows drawn through Body::draw_rows, and list_drawer::Header). The desktop's one fold animation starts from that state change instead of guessing from a chevron that flips. This gives archived members, the to-do drawer's minus/plus/maximize/more/less, the queue panel and every other header the motion ACTIVE already has.

## Todos

- [ ] git_start_task for the animated expand/collapse task
- [ ] Add pixel-motion fold helper and failing checks for ARCHIVED, to-do and queue drawer controls
- [ ] Add FoldControl/FoldExtent registry to aura-ui-terminal App, cleared per frame, exported
- [ ] Record foldable headings and fold-chevron items in Body::draw_rows (fold_state helper in list_heading.rs)
- [ ] Add list_drawer Header::draw recording extent; use it in todo_drawer and queue_panel (incl. Show less)
- [ ] Start ListFold from a pressed control's extent change in turn.rs; keep arrow fallback
- [ ] Split shell/pointer/fold.rs into fold/mod.rs + fold/align.rs under 500 lines
- [ ] Morph from prior frame's row tops (was_tops) in paint/fold.rs; relax same_bands; unit tests
- [ ] Unit tests for controls/extents and desktop fold state for every listed collapsible
- [ ] Update design-system.md fold motion, module docs, changelog.d entry
- [ ] cargo fmt, clippy -D warnings, tests for touched crates, check_file_size.sh
- [ ] git_ship and report queue entry id plus animated places

<!-- end of generated header: edit below -->

## How it works today

The desktop has one fold motion. It lasts `aura_ui::design::FOLD` (150 ms) with the `fold_progress` cubic ease-out, which `paint::TURN` and `paint::eased` re-export. `shell/pointer/turn.rs` and `shell/pointer/fold.rs` start it, and `paint/fold.rs` draws it. Nothing tells it a fold happened, so it guesses: `watch_folds` writes down the fold arrows on the row a press landed on. After the next draw, `turn_chevrons` looks for one of those arrows that flipped. Only then does `ListFold::build` line up the rows before and after the click and move them over `FOLD`.

That guess misses some cases:

- Buttons that change a list's height without flipping a chevron on the pressed row never animate. In the to-do drawer these are `+N more` / `less` and maximize `⤢`. In the queue panel they are `+N more` and the `Show less` row. When the drawer moves, the minus `—` and plus `+` toggle also depends on a guess about which row the moved chevron is on now.
- ARCHIVED passes `side_folds.rs`, but that test only checks the timing of the `Fold` value. It never checks that pixels move. A likely cause of the jump is `paint/fold.rs`'s `Morph`, which places rows with this frame's row tops only. Since q971, a band's rows are rescaled by how many heading rows it holds (`RowPitch::of`, `ListBand::heads`). Opening ARCHIVED adds day headings, so every row of the band gets a new height in the first frame, and only then does the fold start from there. A second possible cause is a scrollbar or width change that stops the before and after rows from matching.

The motion itself stays as it is. What changes is who starts it, and the drawing becomes robust to pitch changes.

## Phase 1: Measure first

Add a pixel-level helper to `shell/pointer/tests/support.rs`. It clicks a control and records the y position of a sentinel row's quads below the fold at four moments: before the click, as the click lands, at 50 ms, and after `FOLD`. It asserts three things:

- Nothing moves as the click lands (no jump).
- At 50 ms the sentinel is strictly between where it started and where it ends.
- After `FOLD` it is settled.

Run it against today's code for ACTIVE, ARCHIVED (with several days, cloud machines, a list longer than the panel, the heading hovered), the to-do drawer's `—`, `+`, `+N more`, `less` and `⤢`, and the queue panel's chevron, `+N more` and `Show less`. The failures confirm the root causes above before anything changes. These checks then stay as the regression tests.

## Phase 2: Collapsibles report themselves (aura-ui-terminal)

Add `app/fold_controls.rs`, kept per frame the way `list_bands` is (cleared in `renderer/mod.rs` next to `clear_list_bands`):

```rust
pub enum FoldExtent { Folded, Open, Expanded, Maximized }
pub struct FoldControl {
    pub key: u64,          // which collapsible: panel tab + label (+ nth repeat)
    pub hit: Rect,         // cells whose click may fold or expand it
    pub anchor: Position,  // its header row, where the list opens or closes
    pub extent: FoldExtent,
}
impl App { pub fn fold_controls(&self) -> &[FoldControl]; pub(crate) fn note_fold_control(..); }
```

Export it from `lib.rs`. Two shared places record controls, so no list or drawer does anything itself:

- `renderer/chrome.rs` `Body::draw_rows`, which every side-panel list goes through (MEMBERS, INFO, TASKS, HISTORY, QUEUE days, CHANNELS groups, the agents archive, PROJECTS, REPO, SANDBOX, INBOX). It records every `ListRow::Heading` whose `fold` is `Some(open)`. It also records every item row whose icon is the shared `fold_chevron`. To recognise that chevron, add a helper `fold_state(&StatusIcon) -> Option<bool>` next to `fold_chevron` in `aura-ui-widgets` `list_heading.rs`, so the component that draws the chevron is also the one that recognises it.
- `renderer/list_drawer/mod.rs`. Add `Header::draw(frame, app, header_rect, extent)`, which writes the line and records the control with the whole header row as its hit area. Add a `note_extra_hit` for the `Show less` row. `todo_drawer` and `queue_panel` call it in place of `header.line(..)` plus `render_widget`. The to-do drawer's extent is `Folded`, `Maximized`, `Expanded` (while `less` shows) or `Open`. The queue panel's is `Folded`, `Expanded` or `Open`.

## Phase 3: The desktop starts the motion from the state change

In `shell/pointer/turn.rs`, `Press` also keeps the `FoldControl` under the press, taken from the frame on screen. After the draw, `turn_chevrons` looks up the control with the same key. If its extent changed, it builds the `ListFold` with the control's current anchor as the marker and its earlier anchor row as `from`. It does this whether or not an arrow flipped, so the drawers' buttons and headers that move are handled the same way. The chevron still turns, through the existing `flipped` lookup. The arrow-only guess stays as the fallback for anything not reported, such as the native chat's rows, which `chat/fold.rs` already animates on `TURN`.

`shell/pointer/fold.rs` is 452 lines. Split it into `fold/mod.rs` and `fold/align.rs` (row matching and its tests) so the new code fits under 500 lines.

## Phase 4: Rows move from where they were painted

In `paint/fold.rs`, `Morph` takes the row tops of the frame before the click as well as this frame's. `ListFold::build` computes them from `Prior`'s bands and cells with the same `Lines::new`, and `Fold` gains a `was_tops` slice. A row that stays slides from its old top to its new one. A row that is going is clipped against the old geometry it was painted with. This handles a rescaled band (new heading rows) or a moved border. It also removes the requirement that the bands match before and after, so `same_bands` can relax to checking only columns and rows. Unit tests in `paint/fold_tests.rs` cover a band whose pitch changes across the fold.

## Decisions

- Folds and expansions are animated when they come from a click. Keyboard folds (`Alt+L`, `Alt+M`) still switch at once, as `docs/design-system.md` already documents. Otherwise a channel switch could set off a spurious fold, because a section in the new channel has a different open state.
- A collapsible's key is its panel tab plus its label, plus which repeat it is when the label occurs more than once. Within one press, a list never has two collapsibles with the same label in a way that matters.
- The settings and profile pages (`renderer/shell/page.rs`) use only plain headings, so they have nothing to fold. The report will say so rather than invent collapsibles.

## Docs and checks

- Update the Fold motion entry in `docs/design-system.md`: one component owns it, and any `ListHeading` drawn through `Body::draw_rows` or any `list_drawer::Header` animates with no per-site work. Update the comments at the top of `turn.rs` and `fold.rs` to match.
- Add `repos/aura-harness/changelog.d/<branch-last-part>.md`.
- Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal -p aura-ui-widgets -p aura-desktop`, and `bash scripts/check_file_size.sh`.
- Ship with `git_ship`. If the queue warns of conflicts in `list_drawer`, `queue_panel` or `todo_drawer`, where other members are working, pull main and resolve them.

## What could go wrong

- The pixel check may show that ARCHIVED's jump has a cause other than the pitch rescale, such as the rows not matching because of a scrollbar. Phase 1 exists to find that out. The fix then goes into `fold/align.rs` row keys, trimmed of the scrollbar column, and gets a regression test.
- Other agents are reworking the queue panel's sections. Keeping the drawer change to the single `Header::draw` call keeps the merge small.
