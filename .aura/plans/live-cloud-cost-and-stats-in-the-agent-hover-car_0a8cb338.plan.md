---
name: Live cloud cost and stats in the agent hover card
overview: Price cloud agents' model calls and their machine as the cost accrues, keep the machine's running cost on its ledger so it survives restarts, and make the member hover card refresh its cost, tokens, time and machine state live in the terminal and the desktop app, repainting only when a value changed.
created_at: 2026-12-06T01:10:31Z
author: 9d04d194f2317d433bcee3a8eb2ab46bebe475256c5f465eda494d0dee8a139c
model: claude/claude-opus-5-5
machine: aura-rus519-9d04
todos:
- id: shared-types
  content: Add VmEvent::Accrued, ModelCallNotice + PROGRESS_MODEL_CALL, MachineCostView and PlacementState.machine_cost
  status: pending
- id: node-pricing
  content: Price node turn usage in finalize.rs and send model_call progress frames from the node sink
  status: pending
- id: hub-live-calls
  content: Map model_call progress to RemoteEvent::ModelCall, skip it in replay, forward it as CallStats in the app
  status: pending
- id: app-backfill
  content: Price unpriced single-model checkpoint copies in hud::session_totals (hud_pricing.rs)
  status: pending
- id: cost-meter
  content: Split cost.rs into cost/ and add CostMeter with incremental, gap-aware accrual, resume and settle
  status: pending
- id: hub-meters
  content: Wire the meter into HostTrack, cost(), seeding, accrued ledger rows on usage tick, sleep and shutdown
  status: pending
- id: app-machine-cost
  content: Fill PlacementState.machine_cost for placed agents and hide Accrued rows from HOST events
  status: pending
- id: card-ui
  content: Show the Machine fact on the member card and read it from the member's PlacementState
  status: pending
- id: live-redraw
  content: Skip unchanged SetPlacement redraws and redraw when a hovered off-screen member's HUD changes
  status: pending
- id: tests
  content: Add tests for pricing, meter, ledger resume, live forward, card facts, terminal redraw and desktop card
  status: pending
- id: ship
  content: Changelog entry, fmt, clippy, tests, file-size check, merge main, git_ship
  status: pending
---

# Live cloud cost and stats in the agent hover card

Price cloud agents' model calls and their machine as the cost accrues, keep the machine's running cost on its ledger so it survives restarts, and make the member hover card refresh its cost, tokens, time and machine state live in the terminal and the desktop app, repainting only when a value changed.

## Todos

- [ ] Add VmEvent::Accrued, ModelCallNotice + PROGRESS_MODEL_CALL, MachineCostView and PlacementState.machine_cost
- [ ] Price node turn usage in finalize.rs and send model_call progress frames from the node sink
- [ ] Map model_call progress to RemoteEvent::ModelCall, skip it in replay, forward it as CallStats in the app
- [ ] Price unpriced single-model checkpoint copies in hud::session_totals (hud_pricing.rs)
- [ ] Split cost.rs into cost/ and add CostMeter with incremental, gap-aware accrual, resume and settle
- [ ] Wire the meter into HostTrack, cost(), seeding, accrued ledger rows on usage tick, sleep and shutdown
- [ ] Fill PlacementState.machine_cost for placed agents and hide Accrued rows from HOST events
- [ ] Show the Machine fact on the member card and read it from the member's PlacementState
- [ ] Skip unchanged SetPlacement redraws and redraw when a hovered off-screen member's HUD changes
- [ ] Add tests for pricing, meter, ledger resume, live forward, card facts, terminal redraw and desktop card
- [ ] Changelog entry, fmt, clippy, tests, file-size check, merge main, git_ship

<!-- end of generated header: edit below -->

## Why a cloud agent's card says "Not priced"

The member hover card (`aura_ui::member_card`, drawn by `aura-ui-terminal/src/renderer/member_card.rs` and painted from the same grid by the desktop) shows the HUD's `SessionStats` of the member. Its Cost line is `NOT_PRICED` when no call had a price. Investigation found four causes:

- **The node never prices a turn.** `aura-node/src/gateway/session/helpers/finalize.rs::accumulate_turn_usage` adds tokens to the session's `SessionUsage` but leaves `cost_usd`, `priced` and `unpriced_calls` at their defaults. The app shows a cloud agent's totals from the copy of that checkpoint, so every cloud agent reads `priced: false`, `unpriced_calls: 0`, which prints "Not priced".
- **Cloud turns report no per-call usage.** `RemoteEvent::ModelCallEnd` carries nothing and `cloud/forward.rs` ignores it. Tokens and cost reach the card only when the turn ends and its checkpoint is copied, so a long cloud turn shows stale numbers throughout.
- **The machine's cost never reaches the card.** `CloudHub::cost` (boxd's meter plus an estimate from the 5 s host samples) only feeds the HOST tab.
- **The machine estimate is in memory only, and covers one hour.** Samples are capped at 720 (one hour). With no boxd meter reading, which needs an org admin key and is the common case, "So far" counts only the last hour. It drops to zero on restart, and nothing is written down. `cost()` also reads 200 ledger rows from the store on every call, every 3 s per agent.

The live-update gap is in the terminal app. A HUD command for an agent off screen (`agent_views/offscreen.rs::process_offscreen_command`) restores the redraw flag, so the card of a hovered member that isn't on screen picks up new totals only on the next 1 s idle frame. Meanwhile every `SetPlacement`, sent every 3 s per cloud agent, forces a redraw even when nothing changed.

## Decisions

- **Machine cost is its own line, not summed into Cost.** boxd bills in euro and models are priced in USD at list prices. Summing them would need an exchange rate we don't have. The card shows `Cost $1.24` (models) and `Machine €0.4210 · €0.0510/h` (or `· asleep`). Both are durable per agent and restored after a restart.
- **The machine total lives on the machine's ledger.** It is recorded per agent, not per turn. The per-turn footer groups usage by sign-in and has no notion of a machine, which runs across turns, so no per-turn machine split is added.
- **Only the placed agent carries the machine cost.** A machine's cost is counted once, on the agent placed on it, as HOST already does. Agents spawned on that machine show no Machine line.
- **Durable rows use a new `VmEvent::Accrued` (`"accrued"`).** The row reuses `VmUsage.cost_micro` and `until_ms` and holds the running total (meter plus estimate) through `until_ms`. `latest_reading` keeps reading only `usage` and `destroyed` rows, so boxd's figure stays authoritative. Rows are written every 5 minutes (the existing usage tick) when the total grew, plus on sleep and on hub shutdown, so a crash loses at most 5 minutes of estimate. Stretches over 60 s between samples are not priced: the machine was asleep or the socket was down.
- **Live per-call usage rides an existing wire message.** The node sends a `Progress` frame with a new stage, `model_call`, whose message is a JSON `ModelCallNotice`. Older hubs already drop unknown stages, and older nodes simply send none. Calls replayed while a socket is quiet are dropped, not counted twice. The copy at turn end restores exact totals.
- **Older checkpoints are priced on load.** In the app, a copied `SessionUsage` with calls, no price, no unpriced calls and exactly one model is priced at that model's list price. Local models stay free.
- **The repaint policy is event-driven, with the existing tick for time.** Both hosts already draw an idle frame every second, which advances the Session time. New values repaint at once, and only when they differ.

## Phase 1: Shared types

- In `aura-core-types/src/types/vm.rs`, add `VmEvent::Accrued` with `as_str` returning `"accrued"`, and update the module docs.
- In `aura-agent/src/events/`, add `PROGRESS_MODEL_CALL = "model_call"` and a new `model_call.rs` with `ModelCallNotice { model, route, input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens }`. Give it serde defaults and `ModelCallNotice::from_debug(&DebugEvent) -> Option<Self>` for `DebugEvent::LlmCall`. Re-export both from `lib.rs`.
- In `aura-ui/src/host.rs`, add `MachineCostView { total: String, per_hour: Option<String> }` (Eq, serde) and a `machine_cost: Option<MachineCostView>` field on `PlacementState`, with serde default and skip-if-none. Fix the struct literals the compiler flags with `machine_cost: None`.

## Phase 2: Price cloud model calls, live

- **Node.** In `finalize.rs`, extract a pure `turn_price(model, loop_result) -> (f64, bool, u32)`. It uses `aura_model::model_catalog::{estimate_cost_usd, backend_for}` on the turn's summed usage, cache tokens included: priced when a price is known, free for local, and all of the turn's calls counted unpriced otherwise. Fill it into `accumulate_turn_usage`. Pricing is linear, so pricing the summed tokens at the session model equals pricing each call. Calls the turn sent to a fallback model are priced at the session model.
- **Node sink.** In `helpers/sink.rs`, implement `on_debug`: a `DebugEvent::LlmCall` pushes `OutboundMessage::Progress { stage: PROGRESS_MODEL_CALL, message: json(notice) }`.
- **Hub.** In `hub/outbound.rs::map_progress`, map that stage to a new `RemoteEvent::ModelCall(ModelCallNotice)`. In `hub/follow/replay.rs::Showing::keep`, don't keep it, and fix any other exhaustive matches.
- **App.** Add `event_loop/cloud/call_usage.rs::counts_model_call(ui, extras, event)`. It turns the notice into an `aura_gate::compare::ModelCall`, runs `hud::call_stats` with `extras.context_limit` and sends `UiCommand::CallStats`. Chain it in `forward.rs` next to `follows_todos`. That file is at 491 lines, so it gets one line.
- **App backfill.** Add `event_loop/hud_pricing.rs::priced_copy(&SessionUsage) -> SessionUsage` as the backfill above, and apply it in `hud::session_totals`.

## Phase 3: Machine cost, accrued and recorded

- Turn `aura-engine-cloud/src/cost.rs` into `cost/mod.rs`, moving its tests to `cost/tests.rs`. Add `cost/meter.rs` with `CostMeter`, which keeps:
  - `base` and `base_ms`, from the ledger's `Accrued` row or boxd's reading;
  - `live`, the cost priced pair by pair since then;
  - the last sample, the rate, the reading applied, the currency, `seeded` and `recorded`.
- `CostMeter` has these methods:
  - `add(&CostModel, CostSample)` is O(1) per sample and skips gaps over `MAX_GAP_MS` (60 s).
  - `pause()` runs on sleep.
  - `resume(&[VmPayload])` takes the latest `Accrued` row as base and applies `latest_reading`.
  - `settle(&CostModel, &UsageReading, &[CostSample])` re-bases on a newer reading. It sets base to the reading and live to what was priced since `until_ms` when the samples reach back to `until_ms` or the reading is complete. Otherwise it keeps the larger total.
  - `total()`, and `estimate() -> CostEstimate` in the shape HOST already uses.
  - `take_unrecorded() -> Option<VmUsage>` returns a value only once seeded and only when the total grew.
- Add `meter: CostMeter` to `HostTrack` in `hub/mod.rs`. `hub/machines.rs::track` feeds the meter. `cost()` returns `meter.estimate()` after a lazy `settle` with `view.usage`, with no ledger read per call.
- Add `hub/meters.rs` with these functions:
  - `seed_meters(self: &Arc<Self>)` runs on the 5 s maintenance tick. Only placed agents whose meter isn't seeded are read, through `spawn_blocking`.
  - `record_accrued(self: &Arc<Self>)` runs on the usage tick after `record_usage`, through `spawn_blocking`.
  - `record_accrued_now()` runs in `shutdown()`, a few small appends at exit, and for one agent in `sleep()` together with `pause()`.
- In `fleet/usage.rs`, add `pub fn record_accrued(&self, agent, usage, currency)`, which writes `base_row(VmEvent::Accrued, ..)` to the machine's ledger.
- In `aura-app/src/cloud/host_info`, `events_section` skips `Accrued` rows. Add `machine_cost_view(&CostEstimate, asleep) -> MachineCostView` using `format_money`.
- In `event_loop/cloud/view.rs::placement_state`, fill `machine_cost` for the agent placed on the machine (`placed == agent`) from `cloud.cost(agent)`. The publisher already sends it every 3 s.

## Phase 4: The card, live in both UIs

- In `aura-ui/src/member_card`, add `machine: Option<MachineCostView>` and `asleep` to `MemberCard`, with `with_machine(..)`. `facts()` adds a `Machine` fact (`€0.4210 · €0.0510/h`, `€0.4210 · asleep`, or the total alone) after the usage facts or the "No model calls yet" placeholder, before the workspace.
- In `renderer/member_card.rs::render`, read the member's `PlacementState` (a new `App::placement_state_of(&str)` in `host_tab/mod.rs`) and pass its `machine_cost` and `asleep`.
- In `commands/mod.rs::lists_nothing_new`, an unchanged `SetPlacement` (equal to the stored state) is dropped without a redraw. A changed machine cost repaints.
- In `agent_views/offscreen.rs::process_offscreen_command`, when the command's agent is the hovered card's member, compare its HUD stats and todos before and after. Ask for a redraw only when they changed. The clone happens only for that agent.
- The Session line keeps advancing on the hosts' existing 1 s idle frame (`terminal/frames.rs::IDLE_FRAME`, desktop `IDLE_REDRAW_TICKS`). No new timer is added.

## Tests

- **`aura-core-types`:** `Accrued` round-trips as `"accrued"`.
- **`aura-agent`:** a notice built from `LlmCall` round-trips through JSON.
- **`aura-node`:** `turn_price` covers a priced model, a local model (free) and an unknown model (unpriced calls).
- **`aura-engine-cloud`:**
  - The `map_progress` stage maps to `ModelCall`, and replay drops it while quiet.
  - The meter: incremental pricing equals `CostModel::between` summed; a gap over 60 s isn't priced; `resume` from an `Accrued` row adds the base so the total survives a restart; `settle` re-bases on a reading; `take_unrecorded` is `None` before seeding and when unchanged.
  - A hub-level test, if `hub/test_support.rs` allows it: record, then a new hub over the same store seeds the same total.
- **`aura-app`:**
  - `priced_copy` prices a single-model copy and leaves local and multi-model copies alone.
  - A forward test: a `ModelCall` event sends `CallStats` with a cost.
  - `machine_cost_view` formatting.
- **`aura-ui`:** the Machine fact while awake, asleep, and with no calls.
- **`aura-ui-terminal`:**
  - A hovered off-screen member's card shows new tokens after a `ForAgent CallStats` and asks for a redraw; an identical `SetSessionTotals` and an identical `SetPlacement` don't.
  - `SetPlacement` with a machine cost shows `Machine  €0.4210 · €0.0510/h` on the card.
- **`aura-desktop` (`shell/snapshot/member_card.rs`):** the open card shows the Machine line and updates its tokens after an off-screen `CallStats`, with no pointer move.

## Finishing

- Add `repos/aura-harness/changelog.d/<branch-last-part>.md` with a Fixed entry (cloud agents' cost priced, machine cost recorded) and a Changed entry (the card refreshes live).
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, the touched crates' tests and `bash scripts/check_file_size.sh`. Keep every file under 500 lines and every function under 50.
- Pull main and resolve conflicts keeping both sides: RUS509's right-click menu and RUS512's zui move are nearby. Then `git_ship`.

## What could go wrong

- **Missed machine time.** A machine running while the app is closed and boxd's meter is denied can't be estimated. The ledger total resumes from the last row, and that time is missed.
- **Rows hidden from the seed.** If more than 200 rows were written after the last `Accrued` row, the seed won't find it, so read 500. Usage rows are written every 5 minutes, which puts that row out of reach after about a day of sleep. Even then boxd's reading, when there is one, still sets the base.
- **Existing tests may break.** Tests that assert exact ledger event lists after a sleep could see an extra `Accrued` row. Rows are only written for seeded meters that grew, which those tests normally don't reach.
