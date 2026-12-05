---
name: Stagger the working spinner per agent
overview: Give each busy item's braille spinner its own starting phase, derived from a stable hash of the agent's (or channel's, or project's) id, in both the terminal renderer and the desktop's retouched quads. Speed and glyphs stay the same; only the offset changes.
created_at: 2026-12-05T00:52:25Z
author: 3e4baeb4953da9a1fb2da7a5d9f5e89276ac3cc837c8041cf4f843cc4b3d5fd9
model: claude/claude-opus-5-5
machine: aura-rus415-3e4b
todos:
- id: widgets
  content: Add phases, held marks per phase, spinner_phase hash and unhold support in aura-ui-widgets animation, with tests
  status: pending
- id: app-api
  content: Add App::spinner_char_for and test-only set_animation_frame in aura-ui-terminal
  status: pending
- id: renderer
  content: Key working_icon by agent, channel or project id at every call site
  status: pending
- id: desktop
  content: Carry the phase in GlyphKind::Spinner, held_kind, motion restamp and fold align; add motion tests
  status: pending
- id: tests
  content: Add renderer/tests/spinner_phases.rs covering different frames and stability across reorders with a fixed frame
  status: pending
- id: checks
  content: Run fmt, tests, clippy and file-size check for the three crates; fix fallout
  status: pending
- id: ship
  content: Add changelog fragment and git_ship
  status: pending
---

# Stagger the working spinner per agent

Give each busy item's braille spinner its own starting phase, derived from a stable hash of the agent's (or channel's, or project's) id, in both the terminal renderer and the desktop's retouched quads. Speed and glyphs stay the same; only the offset changes.

## Todos

- [ ] Add phases, held marks per phase, spinner_phase hash and unhold support in aura-ui-widgets animation, with tests
- [ ] Add App::spinner_char_for and test-only set_animation_frame in aura-ui-terminal
- [ ] Key working_icon by agent, channel or project id at every call site
- [ ] Carry the phase in GlyphKind::Spinner, held_kind, motion restamp and fold align; add motion tests
- [ ] Add renderer/tests/spinner_phases.rs covering different frames and stability across reorders with a fixed frame
- [ ] Run fmt, tests, clippy and file-size check for the three crates; fix fallout
- [ ] Add changelog fragment and git_ship

<!-- end of generated header: edit below -->

## How the spinner works today

Every list row that shows work in flight gets its icon from `working_icon` in `crates/ui/aura-ui-terminal/src/renderer/agents/mod.rs`, which calls `App::spinner_char()`. In the terminal that returns `braille_frame_str(animation_frame)`. On the desktop (`ticks.instanced`) it returns the held mark `U+FDD0`. The desktop's brush (`paint/brush/glyphs.rs`, `held_kind`) turns that mark into a `Motion::Glyph { kind: GlyphKind::Spinner, .. }` quad, and each step `paint/motion.rs` restamps it with `braille_frame(frame)`. One global frame and no per-item input, so every spinner shows the same glyph.

The same `working_icon` is used by the projects list (agent rows and folded project rows), the channels list, the bench list and the channel member list (`renderer/channel_side.rs`). Other spinners (chat body, HUD status, run log, queue, to-do drawer) are separate widgets for one thing at a time and stay as they are.

## The phase

A spinner's phase is a number from 0 to 9 (one per braille frame), computed with a small FNV-1a hash of a stable key, so it never changes across redraws, reorders or restarts, and costs a few nanoseconds per row. The glyph shown is `braille_frame(frame + phase)`: same ten glyphs, same pace, shifted start.

On the desktop the phase has to survive the trip through the cell grid, so each phase gets its own held mark. `U+FDD0` stays phase 0 (existing tests and copy keep working), and `U+FDD3` to `U+FDDB` are phases 1 to 9 (`U+FDD1`/`U+FDD2` are the aura ring). The marks are stable per agent, so the desktop's row cache still hits frame after frame, and the per-frame restamp just adds the phase.

## Changes

- In `crates/ui/aura-ui-widgets/src/animation/spinner.rs`: add `SPINNER_PHASES`, `HELD_SPINNERS: [char; 10]` (with `HELD_SPINNER = HELD_SPINNERS[0]`), `spinner_phase(key: &str) -> usize` (FNV-1a, modulo 10) and `held_spinner_phase(c) -> Option<usize>`, with unit tests: stable for the same key, all ten phases reached over a set of ids, round trip of marks to phases.
- In `crates/ui/aura-ui-widgets/src/animation/mod.rs`: add `HELD_SPINNER_MARKS: [&str; 10]` (and `held_spinner_mark(phase)`), keep `HELD_SPINNER_MARK` as phase 0, add `is_held(c)` for any held spinner or aura mark, and make `unhold` turn each phase mark into `braille_frame(frame + phase)`. Tests: every mark is one column wide and matches its char; copied text of a phased mark is the phased glyph.
- In `crates/ui/aura-ui-terminal/src/app/session.rs`: add `spinner_char_for(&self, key: &str)` returning the phase's held mark when instanced, else `braille_frame_str(animation_frame.wrapping_add(phase))`. Add a `#[cfg(test)] pub(crate) fn set_animation_frame` so renderer tests can pin the clock.
- In `renderer/agents/mod.rs`: `working_icon(app, key, theme)` uses `spinner_char_for(key)`. Callers pass the agent's `id` (projects agent rows, bench rows, channel members), the channel's `id` (channels list) and the project's label (folded project rows, computed once in `project_line`). The same agent therefore shows the same phase in the projects list and the member list.
- In `crates/surface/aura-desktop`: `GlyphKind::Spinner` becomes `Spinner(u8)` holding the phase; `held_kind` maps any held spinner mark via `held_spinner_phase`; `motion::glyph_char` draws `braille_frame(frame.wrapping_add(phase))`; `drawn_in` matches `Spinner(_)`; `shell/pointer/fold/align.rs::spinner` uses `is_held` so every phase mark still reads as a spinner for fold alignment; `paint/input_slide_tests.rs` uses `Spinner(0)`. Add a small test module in `paint/motion.rs`: at one frame, two phases give different glyphs, and the same phase at the same frame always gives the same glyph.

## Tests with a fixed clock

A new `crates/ui/aura-ui-terminal/src/renderer/tests/spinner_phases.rs` (registered in `renderer/tests/mod.rs`) builds an app with several running agents whose ids hash to different phases (asserted up front), pins the frame with `set_animation_frame`, renders, and checks:

- agents with different phases show different glyphs at the same frame, each equal to `braille_frame(frame + spinner_phase(id))`;
- after `SetAgents` with the list reversed and a second render at the same frame, each agent (found by name) shows the same glyph as before;
- with `set_instanced_motion(true)`, each agent's cell holds its phase's held mark.

## Checks and shipping

Run from `repos/aura-harness`: `cargo fmt`, `cargo test -p aura-ui-widgets`, `cargo test -p aura-ui-terminal --lib`, `cargo test -p aura-desktop --lib`, `cargo clippy -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, and `bash scripts/check_file_size.sh`. Fix any existing test that compared a list row's spinner to `spinner_char()`. Add `repos/aura-harness/changelog.d/stagger-the-working-spinner-per-agent-rus415.md`, then `git_ship`.

## Risks

- A hash collision gives two items the same phase; with ten phases that is expected for about one pair in ten and is acceptable, since the key must be stable rather than positional.
- The new noncharacters must render as one column in ratatui; the width test guards that.
- RUS409 (task list hover) and RUS412 (scrollbars) work nearby; this change touches only spinner timing paths, and the merge queue will flag any overlap.
