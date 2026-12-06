---
name: Turn the chat's reply and plan-card chevrons
overview: In the desktop's native chat, the chevron on another agent's reply (and on a plan card) will turn with the shared fold motion through the same turning-chevron drawing every other fold uses, instead of jumping between two hand-picked icons. It reverses from wherever it is when toggled mid-turn, and pinned-clock tests check the frames in between and the end state.
created_at: 2026-12-05T06:22:15Z
author: 6cadacf821bb5dbc4425f8360ab6443bc7fc406c3adfb8d4556e8bf5e87798cd
model: claude/claude-opus-5-5
machine: aura-rus459-6cad
todos:
- id: chevron-module
  content: Add chat/chevron.rs (FoldChevron, Pen::fold_chevron, Cursor::chevron) and Painted.chevron; use it in inbox_row and the plan card
  status: pending
- id: fold-drawn-arrow
  content: Generalize Arrow in chat/fold.rs to Cells | Drawn, find Inbox/PlanCard arrows, draw the turning chevron
  status: pending
- id: plan-toggle-fold
  content: Start a fold on TogglePlan in shell/pointer/chat.rs
  status: pending
- id: tests
  content: 'Pinned-clock tests: fold unit tests, inbox pixel turn and reversal, plan card fold in native_plan.rs'
  status: pending
- id: docs-changelog
  content: Update COLLAPSIBLES.md and add the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, aura-desktop tests and check_file_size.sh, then git_ship
  status: pending
---

# Turn the chat's reply and plan-card chevrons

In the desktop's native chat, the chevron on another agent's reply (and on a plan card) will turn with the shared fold motion through the same turning-chevron drawing every other fold uses, instead of jumping between two hand-picked icons. It reverses from wherever it is when toggled mid-turn, and pinned-clock tests check the frames in between and the end state.

## Todos

- [ ] Add chat/chevron.rs (FoldChevron, Pen::fold_chevron, Cursor::chevron) and Painted.chevron; use it in inbox_row and the plan card
- [ ] Generalize Arrow in chat/fold.rs to Cells | Drawn, find Inbox/PlanCard arrows, draw the turning chevron
- [ ] Start a fold on TogglePlan in shell/pointer/chat.rs
- [ ] Pinned-clock tests: fold unit tests, inbox pixel turn and reversal, plan card fold in native_plan.rs
- [ ] Update COLLAPSIBLES.md and add the changelog.d entry
- [ ] Run fmt, clippy -D warnings, aura-desktop tests and check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The chevron in question leads the headline of a message another agent sent through the inbox (`ENG19 replied: …`). The terminal UI writes it with the shared `IconView::chevron` in `renderer/chat_lines/inbox.rs`. The terminal draws whole cells, so it flips at once there, and `COLLAPSIBLES.md` says that is how it should be. Nothing changes in the terminal.

The desktop paints the chat natively. `Element::Inbox` is drawn by `Cursor::inbox_row` in `crates/surface/aura-desktop/src/chat/inbox/mod.rs`. It calls `Cursor::chevron`, a separate helper in `chat/plan_card/mod.rs` that stamps `Icon::FoldOpen` or `Icon::FoldClosed` straight into the atlas.

A click (`ChatAction::ToggleGroup`) starts a fold in `chat/fold.rs`, and the block's height follows `FoldMotion`. But `arrow_of` only looks for a chevron in `Element::Mono` rows, so an inbox block has no arrow to turn. The new chevron is painted in its final position and snaps.

The plan card's chevron (`Cursor::fold_and_spots`) has the same fault, and it is worse. `ChatAction::TogglePlan` never asks for a fold (`shell/pointer/chat.rs` line 80), so the whole card also jumps open or shut.

Every other desktop fold chevron turns through `shapes::chevron_in(face, degrees)`, which `shapes::draw` stamps as Carbon's fold icon turned part way. It runs on `aura_ui::design::FoldMotion`: `FOLD`, 150 ms, cubic ease-out, the same in both directions. That is the shared component the chat chevrons should use.

## The change

**One chevron drawing for chevrons the chat paints in pixels.** A new module, `chat/chevron.rs`, replaces `Cursor::chevron`:

- `FoldChevron { element: usize, at: Point }` records where a block's chevron sits: the element it belongs to, and the top left of its square (one line tall), measured from the block's top.
- `Pen::fold_chevron(at, degrees, out)` draws `shapes::chevron_in(ChevronFace::Carbon, degrees)` through `shapes::draw` in the icon gray (`colors.muted`). That is the same path the grid uses for its turning chevrons. Icons are drawn across two cells, so the two cells are centred on the old square (`x = at.x + side / 2 - cell_w`), which leaves the chevron where it is today.
- `Cursor::chevron(at, open)` draws it at rest (0° or 90°) and records the `FoldChevron`.
- `FoldChevron::cells(space)` returns the rectangle it is drawn in. Drawing and the fold's skip both use it.

`Painted` (`chat/block.rs`) gains `chevron: Option<FoldChevron>`, and `Cursor` carries it while painting. `kept_part` keeps it only when its element is among those kept: `painted.chevron.filter(|c| c.element < same)`. `inbox_row` and the plan card's `fold_and_spots` call the new `Cursor::chevron(at, open)`. The old helper and its `Icon` choice go away.

**The fold knows about these chevrons.** In `chat/fold.rs`, `Arrow` becomes `{ element, down, place }`, where `place` is one of:

- `Cells { column, style, face }`, today's chevron in mono rows;
- `Drawn`, a chevron painted in pixels. Its position is read from the new block's `painted.chevron` when it is drawn.

`arrow_of` takes the first element that is `Mono`, `Inbox { open, .. }` or `PlanCard(card)`. A mono element is handled as now. The other two give `Drawn` with `down` set to `open` or `card.open`.

In `Folds::draw`, a `Drawn` arrow skips the quads centred in `FoldChevron::cells` and then calls `pen.fold_chevron` at `top.round() + at.y` with `fold.degrees(now)`, into `out.over`. `Folds::start` stays as it is. It already continues from `under_way.degrees(now)` when a fold of the same block is under way, so a toggle mid-turn reverses from where the chevron is.

**The plan card folds with the motion.** In `shell/pointer/chat.rs`, a done `TogglePlan { block }` also calls `self.painter.chat_mut().fold(block)`, so the card grows or shrinks on `FoldMotion` while its chevron turns. Folds made from the keyboard still switch at once, as everywhere else.

Doc comments that say "group of steps" in `fold.rs` and `paint.rs` will now cover inbox messages and plan cards as well.

## Tests (pinned instants, no sleeps)

All of these use fixed `Instant`s, as the tests in `fold/tests.rs` do, or the stage's pinned `stage.now`.

- `chat/fold/tests.rs`:
  - `arrow_of` finds a `Drawn` arrow on an `Inbox` block and on a `PlanCard` block, with `down` following `open`.
  - On an inbox block, `Folds::start` turns from 0° at `t0` to exactly `FoldMotion::starting(t0).between(0, 90, t)` at `FOLD / 3`. That value lies strictly between 0° and 90°. At `FOLD` it is 90° and the fold is no longer active.
  - Started again at `FOLD / 3`, it continues from the same angle back toward 0° and ends there.
  - The existing arrow test is updated to the new `Arrow` shape.
- `chat/tests.rs`: `paint_hovering` delegates to a new `paint_at(app, painter, text, now)`, so a frame can be painted at a pinned instant. The file stays under 500 lines.
- `paint/probe.rs`: a test accessor, `fold_chevron_cells(id)`, returns the window rectangle of block `id`'s pixel-drawn chevron.
- `chat/inbox/tests.rs`: one `TextSystem` is used throughout. The test paints the reply closed, toggles it (`chat_action` plus `painter.fold`) and paints at `t0`, `t0 + FOLD / 3` and `t0 + FOLD`. In each frame it compares the chevron's mask quad with a reference stamped by `shapes::draw(chevron_in(Carbon, expected))` in the same cells. The same atlas key gives the same quad. The check passes for:
  - 0° at the start;
  - the eased angle part way, where neither rest icon is present;
  - 90° at the end.

  A second test toggles back at `FOLD / 3` and checks that the next frame shows the same angle, and that the chevron ends at 0°.
- `shell/pointer/tests/native_plan.rs`: a click on a card's chevron starts a fold (`painter.chat().folding(stage.now)`). At `FOLD / 3` the card's bottom (`bottom_of`) lies between its closed and open bottoms. At `FOLD` the fold is over and the card is at its open height. If the existing chevron test's later click on the card needs it, `stage.now` moves past `FOLD` first.

## Docs, changelog and checks

- `crates/ui/aura-ui-terminal/COLLAPSIBLES.md`:
  - The inbox row now says its chevron turns.
  - A new row for plan cards (`renderer/chat_lines/plan_card.rs`; desktop `chat/plan_card/`), marked "Native chat block" and "No: snapped" under Before.
  - The Tests section adds the new tests.
- The changelog entry goes in `changelog.d/animate-chat-replies-chevron-rus459.md`, under `### …` / `##### Fixed`. It covers the reply chevron that now turns and the plan card that now folds with the motion.
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`. Then ship with `git_ship`. The branch `aura/animate-chat-replies-chevron-rus459` is already fresh off main, so the work is done on it.

## Decisions

- **The terminal UI stays as it is.** It already draws both chevrons with `IconView::chevron` / `PlanCard::chevron` and flips at once, as `COLLAPSIBLES.md` says every terminal fold does. Wherever the desktop draws a chat in grid cells, `shell/pointer/turn.rs` already turns those chevrons.
- **The plan card is fixed too.** It is the only other chat chevron that snaps. INBOX's thread messages in the right panel already turn, and threads fold only from their menu.
- **The shared widgets are not touched.** `aura-ui-widgets` (`IconView`, `list_drawer`) stays as it is, which avoids conflicts with RUS458's to-do drawer work.
- **The plan card's hover light still goes off while a fold runs**, as it does today while any chat fold runs. That is a 150 ms blink after the click.
