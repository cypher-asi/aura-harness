---
name: 'Chat bar right end: hidden until the plan is known, then faded in'
overview: Hold back the right end of the chat bar over an agent (its info, such as the code and kind, and the PLAN box) until the UI hears the agent's plan state, then fade it in at its final positions. Do the same fade when the PLAN box later appears or goes. The state lives in aura-ui-terminal and is drawn by the desktop's zui chrome with the opacity layers the desktop already uses.
created_at: 2026-12-06T01:56:22Z
author: 27e5313c2a67da87bff0da5036cb4f552351bdd90759fda4b6227277419aa29a
model: claude/claude-opus-5-5
machine: aura-rus530-27e5
todos:
- id: ui-state
  content: Add BarEnd + PaneChrome.end and the PlanReveal state/hooks in aura-ui-terminal (plan_bar/reveal.rs, switching, cmd_set_plan, redraw)
  status: pending
- id: ui-header
  content: Move AgentBar/show/show_agent to renderer/header/agent.rs, add end, wire app.bar_end() in chat_panel
  status: pending
- id: desktop
  content: Carry end into BarLayout, skip PLAN hit while hidden, fade info+PLAN via zui opacity in chrome/view.rs
  status: pending
- id: fixtures
  content: Update PaneChrome/BarLayout test literals and add SetPlan(None) to Stage/snapshot/demo seeds
  status: pending
- id: tests
  content: Add reveal unit tests, renderer bar_end test and desktop chrome bar_end tests
  status: pending
- id: checks-ship
  content: Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; add changelog; git_ship
  status: pending
---

# Chat bar right end: hidden until the plan is known, then faded in

Hold back the right end of the chat bar over an agent (its info, such as the code and kind, and the PLAN box) until the UI hears the agent's plan state, then fade it in at its final positions. Do the same fade when the PLAN box later appears or goes. The state lives in aura-ui-terminal and is drawn by the desktop's zui chrome with the opacity layers the desktop already uses.

## Todos

- [ ] Add BarEnd + PaneChrome.end and the PlanReveal state/hooks in aura-ui-terminal (plan_bar/reveal.rs, switching, cmd_set_plan, redraw)
- [ ] Move AgentBar/show/show_agent to renderer/header/agent.rs, add end, wire app.bar_end() in chat_panel
- [ ] Carry end into BarLayout, skip PLAN hit while hidden, fade info+PLAN via zui opacity in chrome/view.rs
- [ ] Update PaneChrome/BarLayout test literals and add SetPlan(None) to Stage/snapshot/demo seeds
- [ ] Add reveal unit tests, renderer bar_end test and desktop chrome bar_end tests
- [ ] Run fmt, clippy, aura-ui-terminal and aura-desktop tests, file-size check; add changelog; git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop draws the panel title bars itself (`crates/surface/aura-desktop/src/chrome/`, a zui component). The chat bar's data comes from the terminal UI as a `PaneChrome` (`crates/ui/aura-ui-terminal/src/app/panes.rs`). `render_member_bar` and `render_tab_bar` in `renderer/chat_panel/mod.rs` fill its `plan` flag from `App::header_plan()`, which reads `account.active_plan`. In `chrome/layout.rs`, `bar_layout` packs the boxes from the right end: close, expand, `*`, then PLAN (`Row::text_box`), then the info text (for example `RUS519 · rust-engineer`) left of whatever is already there. So when the PLAN box appears, the info jumps left.

**Why the plan state arrives late.** The UI switches on screen at once (`App::switch_on_screen`). `active_plan` only changes when a `UiCommand::SetPlan` arrives, and the session sends that from the side-panel job (`aura-app/src/event_loop/side_panels.rs`, `SidePanels::send_plans`). That job starts only after the session has done its switch work: it reads the record tail, opens the session, sends the chat history, mode, policies and sandbox root. The job then reads and parses every plan file in the workspace before it sends `SetPlans` and `SetPlan`. Until then the bar shows the previous agent's plan, so the PLAN box and the info move once the new state lands. For a running cloud agent, `show_active_agent` sends a `SetPlan(None)` placeholder at once and the real plan comes from the machine later.

**Can it be known up front?** Only partly. The plan's path is in memory in the session at switch time. But the UI has switched before the session hears about it, and any answer arrives after the record read that dominates the wait. A path-only `SetPlan` would replace the listed copy in the Plans tab with an empty view. Decision: no new protocol command and no backend reorder. The wait is the session's normal reply to a switch, plus a give-up limit for the rare case where no `SetPlan` comes.

## The UI side: a plan reveal in aura-ui-terminal

Add a `BarEnd` enum next to `PaneChrome` in `app/panes.rs` and a `pub end: BarEnd` field on `PaneChrome`. Export it from `app/mod.rs` (the existing `pub use panes::{…}` line, so `app/mod.rs` stays at 500 lines) and from `lib.rs`.

```rust
/// How a bar's right end, its info and PLAN button, shows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BarEnd {
    #[default]
    Shown,
    /// Held back: the agent's plan is not known yet; nothing there is drawn or clicked
    Hidden,
    /// Fading in, this far from 0 to 1
    Fading(f32),
}
```

Turn `app/plan_bar.rs` into `app/plan_bar/mod.rs`, with its tests moved to `plan_bar/tests.rs`, and add `app/plan_bar/reveal.rs`. That file holds a `PlanReveal` struct stored on the existing `PlanBar`, which avoids a new `App` field. The struct has three fields: `waiting_since`, `revealed_at`, and `shown` (whether the agent had a plan path when its end was last revealed). It also holds `PLAN_WAIT_LIMIT` (1 s) and these `App` methods:

- `wait_for_plan()` is called from `apply_active_agent` in `switching.rs` when `switched`. It sets `waiting_since`, clears `revealed_at` and `shown`, and covers opening an agent, switching, boot and a channel member's chat.
- `note_plan()` is called at the end of `cmd_set_plan` in `commands/workspace.rs`, which only runs for the agent on screen. While waiting, it reveals. Once revealed, it reveals again only when the presence of a plan path changed: a plan created or cleared mid-turn fades, and todo updates to the same plan do not.
- `reveal_plan_end()` reveals at once. `cmd_switch_failed` calls it after going back to the confirmed agent, because the session sends nothing more for that agent.
- `bar_end()` returns `Hidden` while waiting. During `FADE_IN` (`run_log::FADE_IN`, 180 ms, the chat's and LOG tab's own fade) it returns `Fading(elapsed / FADE_IN)`, and after that `Shown`. It is built on a pure `PlanReveal::end_at(now, held)`, so tests use fixed instants.
- `take_plan_wait_due()` joins `timed_steps` in `redraw.rs`. It reveals once `PLAN_WAIT_LIMIT` passes with no `SetPlan`.
- `bar_end_fading()` joins `animates_every_tick` and `cells_move` in `redraw.rs`, so frames keep coming during the fade. A reveal also sets `ticks.redraw`.
- Under `switching.waits_held` (the front end's test hold, `hold_loading_waits`), a reveal shows at once with no fade and the wait never gives up, so test frames on a made-up clock stay deterministic.

In `renderer/header/mod.rs` (496 lines), move `AgentBar`, `show` and `show_agent` into a new `renderer/header/agent.rs` and re-export them. `AgentBar` gains `end: BarEnd`. Its derived default stays `Shown`, so every other bar is unchanged. `PanelHeader::chrome` sets `end: BarEnd::Shown` and `show_agent` copies `agent.end`. Both `AgentBar` literals in `renderer/chat_panel/mod.rs` add `end: app.bar_end()`.

The terminal's own header does not draw a PLAN button, so terminal rendering is unchanged.

## The desktop side: drawing the end through zui opacity

- In `chrome/mod.rs`, `BarLayout` gains `end: BarEnd`. Update the module doc to describe the held-back and fading end.
- In `chrome/layout.rs`, `bar_layout` copies `pane.end` and lays everything out exactly as before. Positions never depend on `end`, so a revealed end appears where it will stay. `Layout::hit` skips the PLAN box while `Hidden`.
- In `chrome/view.rs`, split the PLAN box out of `boxes` into `plan_box`, keeping the draw order: info, then close/`*`/expand, then PLAN. Pass the info and PLAN nodes through one helper. `Shown` keeps them as they are and `Hidden` drops them. `Fading(o)` wraps them in `Node::stack().place(Rect::default()).opacity(o)`, the same zui opacity the overview row and lightbox already fade with, which `zui_paint::painter::apply_layer` turns into quad alpha.
- In `chrome/quads.rs`, the test adapter's `BarLayout` literal adds `end: BarEnd::Shown`.
- Add `end: BarEnd::Shown` to the `PaneChrome` test literals in `chrome/tests/mod.rs`, `chrome/tabs/tests.rs` and `tab_bar/border_tests.rs`. Add `UiCommand::SetPlan(None)` after `SetActiveAgent` in `Stage::seed` (`shell/tests/mod.rs`), the snapshot `fixtures::seed` and the demo session's `seed` (`demo/mod.rs`), so seeded screens show their bar's end as a real session would.

## Tests

- In `app/plan_bar/reveal.rs` (unit tests): after a switch the end is `Hidden`. `SetPlan` gives `Fading(0.0)` at its instant, about half at `FADE_IN / 2`, and `Shown` at `FADE_IN`. A plan appearing later fades again, while the same plan updated does not. With no `SetPlan` the end shows after `PLAN_WAIT_LIMIT`. A failed switch back reveals the end. Held waits show it at once.
- In the renderer, a new `renderer/tests/bar_end.rs` (registered in `renderer/tests/mod.rs`, reusing `channels_app_with_events` and `click_worker_row`) checks that the hosted member chat bar is `Hidden` after the worker's chat opens. After `SetPlan(Some(..))` it is `Fading` or `Shown`, with `plan` set and the same info.
- On the desktop, a new `chrome/tests/bar_end.rs` checks that `Hidden`, `Fading(0.5)` and `Shown` give the same PLAN rect and info end (no layout shift). `Hidden` paints no quads in the PLAN box or at the info's place and `hit` there is not `Hit::Plan`. `Fading(0.5)` paints the `Shown` quads at the same positions with about half their alpha.

## Checks and shipping

From `repos/aura-harness`, run these:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Fix any desktop shell test that reads the chat bar's end before the plan state is known, by sending `SetPlan` in that test. Write `repos/aura-harness/changelog.d/<branch tail>.md` and ship with `git_ship`.

## Decisions

- Only the info and the PLAN box are held back. Close, expand and `*` never move, so they stay drawn and usable through a switch.
- A later change in whether there is a plan re-fades the whole end at its new positions rather than cross-fading, which reuses the one fade.
- The fade always runs on a reveal, even after a short wait, because the request asks for a fade.
- In narrow bars, a centred member name can still move when the PLAN box comes in, because the layout uses the plan known so far. At normal widths the name and tabs do not depend on it.
- The cloud placeholder `SetPlan(None)` stays. A running cloud agent's end shows at once without PLAN, and PLAN fades in when the machine's plans arrive.
