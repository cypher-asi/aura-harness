---
name: 'Chat/terminal switch: slide the input box and its rule'
overview: When the chat panel switches between CHAT and TERMINAL, the desktop slides the input box, with the rule on its top, down out of view and back up. It runs on the shared fold motion (150 ms, cubic ease-out). The terminal UI only records where the box sits and keeps its instant switch and layout.
created_at: 2026-12-04T18:31:24Z
author: 3babc332429fcc64cfa43eff86a1555d38e952a407fbd9bb5e30c463c0ea020a
model: claude/claude-opus-5-5
machine: aura-rus378-3bab
todos:
- id: branch
  content: git_start_task; check whether FoldMotion is on main, else use FOLD/fold_progress
  status: pending
- id: slot
  content: 'aura-ui-terminal: InputSlot + App::input_slot recorded in renderer::render'
  status: pending
- id: slot-tests
  content: 'renderer/tests/input_slot.rs: chat, terminal, channel, member chat, drawer open'
  status: pending
- id: paint
  content: 'aura-desktop paint/input_slide.rs: input_band + slide_input, shared border-stroke helper'
  status: pending
- id: paint-tests
  content: Unit tests for slide_input at hidden 0, 0.5, 1 and border/spinner handling
  status: pending
- id: shell
  content: 'shell/input_slide.rs: detect switch, FoldMotion, reversal, kept band; wire into paint_frame and dirty'
  status: pending
- id: shell-tests
  content: 'shell/tests/input_slide.rs: both directions, both views, mid-way reversal, cancel, rests'
  status: pending
- id: docs
  content: design-system.md Input slide entry + decision; changelog.d fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests of both crates, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Chat/terminal switch: slide the input box and its rule

When the chat panel switches between CHAT and TERMINAL, the desktop slides the input box, with the rule on its top, down out of view and back up. It runs on the shared fold motion (150 ms, cubic ease-out). The terminal UI only records where the box sits and keeps its instant switch and layout.

## Todos

- [ ] git_start_task; check whether FoldMotion is on main, else use FOLD/fold_progress
- [ ] aura-ui-terminal: InputSlot + App::input_slot recorded in renderer::render
- [ ] renderer/tests/input_slot.rs: chat, terminal, channel, member chat, drawer open
- [ ] aura-desktop paint/input_slide.rs: input_band + slide_input, shared border-stroke helper
- [ ] Unit tests for slide_input at hidden 0, 0.5, 1 and border/spinner handling
- [ ] shell/input_slide.rs: detect switch, FoldMotion, reversal, kept band; wire into paint_frame and dirty
- [ ] shell/tests/input_slide.rs: both directions, both views, mid-way reversal, cancel, rests
- [ ] design-system.md Input slide entry + decision; changelog.d fragment
- [ ] fmt, clippy -D warnings, tests of both crates, check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How the switch looks today

In both the channel view and the agent (member) view, the chat column is the chat panel's body, the sections under it (plan bar, to-do drawer, bench, queue), the input box and the footer (`aura-ui-terminal` `renderer/mod.rs`, `chat_column_rows`). On CHAT, the input box sits at the bottom of the column. Its top border is the rule `├──┤`, shared with the panel or section above it (`input/draw.rs`, `join_divider`), and its bottom border is `└──┘`. On TERMINAL, `App::terminal_inline` gives the input no rows. The prompt follows the output inside the body (`chat_panel/terminal.rs`), the body and sections drop by the box's height, and the column closes with `└──┘` on the same row the box's bottom border used. The desktop snapshots `conversation.txt` and `panes.txt` (from `AURA_DESKTOP_SNAPSHOTS`) confirm this. Every frame swaps this layout in one step. The rule jumps from its divider row to the bottom, and the box disappears.

I read the user's two points as follows. Point 1, "the top border", is that rule: a divider with joints in chat, and gone into the panel's bottom corners in terminal. Point 2 is the input rows under it. Both move together as one band.

## The motion

The terminal UI stays exactly as it is: a terminal can't animate, so it switches at once and keeps its layout. The motion lives entirely in the desktop painter, as the fold motion does. The painter redraws the quads it already painted, moved by whole pixels.

Every frame has one value, how far the box is hidden: 0 in place, 1 slid away. The rule's pixel row is `line = top(rule) + hidden * (top(bottom) - top(rule))`. Rows are plain grid rows between the rule and the bottom border. The quads of the chat column, between the first row of the panel's body and the column's bottom border, are split into two groups:

- **The stack above the rule.** This is the body and the sections, taken from the frame being drawn. It is moved as a block so that its bottom sits on `line`, and it is clipped between the body's first row and `line`. CHAT to TERMINAL raises the terminal's rows and lets them settle down. TERMINAL to CHAT lowers the chat and lets it rise with the box. The space above the rule is never blank and never mixes the two tabs.
- **The band.** This is the rule row and the input rows, from the chat layout. It is moved down by `line - top(rule)` and clipped between `line` and the top of the bottom border. It slides behind the fixed bottom border. At the end, the rule lands on `└──┘`, so its joints become the corners.

The bottom border row, the footer, the title bar and the side borders' upright strokes stay where the frame draws them. Both layouts have the same side borders. Upright strokes on the border columns are excluded the same way `paint/fold.rs` (`Lines::row_of`) excludes them. I move that check into a small shared helper rather than copy it. Spinner quads that move become still while the box slides, because `apply_motion` would otherwise restamp them back at their cell.

Going to TERMINAL, the frame has no box, so the band comes from the last chat frame. If no slide is running, the painter's previous scene is still unshifted, so the band is read from it before the new frame is painted. If a slide is running, the painter keeps the band of each chat frame from before the shift.

**Switching again partway.** A new switch while the box moves starts a new motion from the current `hidden` to the new end, so nothing jumps. The motion runs for the full `FOLD`. Each frame computes `hidden` from the motion and the frame's time. When the motion ends, the slide is dropped, so no state can get stuck. The shell keeps drawing frames only while a slide is running.

**What counts as a switch.** A slide happens only when all of these hold: the same window tab, the same active agent or channel (`App::active_agent_id`), the same grid size and the same column geometry, and `chat_tab()` flips between `Chat` and `Terminal` while the box appears or disappears. That covers the tab click, the `$` key and Esc out of terminal mode. Anything else (another agent, a resize, a detail view, Profile and Settings) cancels the slide and shows the new layout at once.

Timing comes from RUS375's shared `FoldMotion` in `aura_ui::design`: `FOLD`, 150 ms, cubic ease-out, the same in both directions, with `between(from, to, now)`. If its branch (`aura/one-fold-motion-rus375`) hasn't merged when I start, I use `FOLD` and `fold_progress` (the same values), with a TODO note to switch.

## Changes

**`aura-ui-terminal`** records where the box sits, and nothing more:

- A new `InputSlot` (public, `Copy`) holds the chat column's `x` and `width`, `body` (the first row of the chat panel's body), `rule: Option<u16>` (the row over the input box, `None` while the terminal's prompt is inline) and `bottom` (the column's last bordered row, the row above the footer).
- `App::input_slot() -> Option<InputSlot>` returns it. `renderer::render` sets it from `frame_layout` each frame on Home, and to `None` elsewhere. It lives next to the other per-frame areas (`app/areas.rs`, or a new `app/input_slot.rs` if that file grows past its share).

**`aura-desktop`**:

- New `paint/input_slide.rs`. It holds `InputSlide { columns, body, rule, bottom, shown, hidden }`, plus `Painter::input_band(...)`, which returns the band quads of the scene as painted, upright border strokes excluded. It also holds `Painter::slide_input(...)`, which moves and clips the scene's quads as described and returns the frame's unshifted band when the frame shows the box. Its row tops come from the grid metrics and the shared grid-origin helper in `paint/fold.rs` (made `pub(super)`). `paint/mod.rs` gets only the `mod` and `use` lines. It is at 498 lines, so if it passes 500, `Slide` moves out to its own file.
- New `shell/input_slide.rs`. It holds `InputSlides`: the last frame's slot, tab and agent, the running motion (`FoldMotion` plus `from` and `to`), and the kept band. `Shell::paint_frame` (`shell/refresh.rs`) asks it before painting (to take the band from the previous scene) and after (`slide_input`). It runs before `lift_notice` and `apply_motion`. `Shell::frame` (`shell/mod.rs`) adds `|| self.input_slides.sliding(now)` to the dirty check.
- The pointer keeps using the new layout during the 150 ms, as it does during a fold.

**`docs/design-system.md`** gets a Components entry named "Input slide", and a Decisions entry covering what moves, what stays, the switch-only trigger, the reversal rule, and that a terminal switches at once. It names `FoldMotion` and `FOLD` as its tokens. There is also a fragment at `repos/aura-harness/changelog.d/chat-terminal-switch-transition-rus378.md`, with a `###` title and `##### Changed`.

## Tests

- `aura-ui-terminal`, `renderer/tests/input_slot.rs` (registered in `renderer/tests/mod.rs`). These are the final layouts. In the agent view on CHAT, `rule` is the `├…┤` row right over the input text and `bottom` is the `└…┘` row. On TERMINAL, `rule` is `None`, with the same `bottom`, `x`, `width` and `body`, and no `├` on the old rule row. The same checks run for a channel's chat and a member's chat, and with the to-do drawer open (the rule is the drawer's bottom rule). The existing terminal pane tests show that the terminal's screen is unchanged.
- `aura-desktop`, unit tests for `paint/input_slide.rs` on a small synthetic grid, in the style of `fold_tests.rs`. At hidden 0, the band is in place and the stack is raised by the band's height. At 0.5, both are offset halfway and clipped. At 1, the band is fully clipped and the stack is unmoved. Upright border strokes never move. Shifted spinners become still.
- `aura-desktop`, `shell/tests/input_slide.rs` (stage harness, `stage()` and `session`), for the agent view and a channel. These are the motion states. The test clicks TERMINAL, steps `now` by `FOLD/3` and then `FOLD`, and finds the rule's horizontal line quad in the chat column. At the switch it is at the old rule row. Partway it is strictly between the two rows and eased (more than linear at a third). At the end it rests on the bottom row, and the scene equals a fresh frame with no slide. The reverse path is checked the same way. A switch back at `FOLD/3` makes the line continue from where it was, within 1 px, then return. A switch to another agent mid-slide ends it at once. `sliding` turns false after `FOLD`, so frames stop.

To finish, from `repos/aura-harness`: `cargo fmt --all -- --check`, then `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, then `cargo test -p aura-ui-terminal -p aura-desktop`, then `bash scripts/check_file_size.sh`. Then `git_ship`.

## Decisions

- "Top border" is taken to mean the rule on the input box's top (the divider), which becomes the panel's bottom corners on TERMINAL. It moves with the input band rather than fading in place. If the user meant the panel's title-bar edge, that is a follow-up. The tab accent there already swipes (`TabSwipe`).
- The content of the new tab shows at once. Only the input band and the stack above it move. No cross-fade between the tabs' bodies.
- A reversal partway runs a full `FOLD` from the current point. The shared motion's duration is not shortened.
- No change to the input box's contents (RUS373's area) or to the terminal UI's layout.
