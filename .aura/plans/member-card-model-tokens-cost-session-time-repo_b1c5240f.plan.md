---
name: 'Member card: model, tokens, cost, session time, repo and branch'
overview: 'Add a facts block to the channel member hover card: the models the member''s session used, its input/output/cache tokens, its cost, how long its session has run, and its repo and branch. All of it comes from data the harness already keeps, and the card shows clear placeholders when a value is unknown. The terminal draws the block and the desktop shows the same cells.'
created_at: 2026-12-05T20:33:36Z
author: d1641251af88e687ce69ac461858ae8a96b2916d00f285568d292115d42e0491
model: claude/claude-opus-5-5
machine: aura-rus486-d164
todos:
- id: branch
  content: git_start_task off main (RUS474's card change has landed)
  status: pending
- id: totals
  content: Add started_ms to SessionTotals and SessionStats; restore keeps compactions for the same session
  status: pending
- id: app-send
  content: 'aura-app: session_totals(usage, started_ms); send totals at local turn end, on session reset and fresh task'
  status: pending
- id: startup
  content: aura-agent load_current_at_rest; member_todos sends members' totals at startup
  status: pending
- id: model
  content: 'aura-ui: split member_card into a module; add MemberUsage, workspace, facts(now_ms), format_duration'
  status: pending
- id: render
  content: Terminal renderer draws the facts block from the HUD stats and the row's workspace
  status: pending
- id: tests
  content: 'Tests: aura-ui facts and placeholders, hud restore, terminal card, desktop snapshot, checkpoint loader, aura-app totals'
  status: pending
- id: docs
  content: Update design-system.md and STYLEGUIDE.md; add changelog.d entry
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, crate tests, check_file_size.sh; git_ship
  status: pending
---

# Member card: model, tokens, cost, session time, repo and branch

Add a facts block to the channel member hover card: the models the member's session used, its input/output/cache tokens, its cost, how long its session has run, and its repo and branch. All of it comes from data the harness already keeps, and the card shows clear placeholders when a value is unknown. The terminal draws the block and the desktop shows the same cells.

## Todos

- [ ] git_start_task off main (RUS474's card change has landed)
- [ ] Add started_ms to SessionTotals and SessionStats; restore keeps compactions for the same session
- [ ] aura-app: session_totals(usage, started_ms); send totals at local turn end, on session reset and fresh task
- [ ] aura-agent load_current_at_rest; member_todos sends members' totals at startup
- [ ] aura-ui: split member_card into a module; add MemberUsage, workspace, facts(now_ms), format_duration
- [ ] Terminal renderer draws the facts block from the HUD stats and the row's workspace
- [ ] Tests: aura-ui facts and placeholders, hud restore, terminal card, desktop snapshot, checkpoint loader, aura-app totals
- [ ] Update design-system.md and STYLEGUIDE.md; add changelog.d entry
- [ ] cargo fmt, clippy -D warnings, crate tests, check_file_size.sh; git_ship

<!-- end of generated header: edit below -->

## How the card works today

RUS474's change (code-hover) is on main as 37579019, so this builds on main. The card model is `MemberCard` in `crates/ui/aura-ui/src/member_card.rs`. It is built in `crates/ui/aura-ui-terminal/src/renderer/member_card.rs` from the member's row (`AgentSummary`) and the HUD the UI keeps for each agent (`App::hud_of`). The renderer draws it in the shared hover-card frame. The desktop does not have its own card: it paints the terminal's grid cells (`aura-desktop/src/shell/snapshot/member_card.rs` tests this). So one model and one renderer cover both front ends.

The data the new fields need already exists:

- **Tokens, cost and models**: `SessionStats` in `aura-ui-terminal/src/app/hud/mod.rs` keeps these per agent. It is filled by `CallStats` and `SetSessionTotals`, and `/cost` uses the same numbers. Cost uses `SessionStats::cost_label` (`$0.042`, `$0.042+?`, or none), tokens use `aura_ui::format::format_tokens` (`12.4k`).
- **Repo and branch**: `AgentSummary::workspace` (`WorkspaceView`, with `owner/name` and branch). The channels list already fills it for local and cloud members (`channels/workspaces.rs`).
- **Session start**: `AgentSession::started_ms` and `SessionCheckpoint::started_ms` exist in the app, but `SessionTotals` does not carry them to the UI yet.

## Decisions

- **Runtime shows the age of the member's current session**, labelled `Session`. A channel member's session starts with its task: a new task usually goes to a new member, and a fresh assignment resets the session. The session is also exactly the span the tokens and cost cover, so all the numbers describe the same period. The time of the current turn would reset on every plan, build and ship turn, so it says less. The line shows only when the member has made at least one model call and the start is known. That keeps out sessions opened without a checkpoint, whose start would be the app's start.
- **Model** lists the models the session's calls went to (`SessionStats::models`, oldest first). The label is `Model` for one and `Models` for several, joined with `, ` and cut with `…`. Model selection is global, and Gate can route turns to different models, so the session's own models are the honest per-agent answer.
- **Branch is plain text, not a link.** The card closes as soon as the pointer leaves the member's code, so a link inside it could never be clicked. Making it look like a link would mislead. This goes in the report.
- **Placeholders**: if the UI holds no HUD for the member, or it has made no calls, one muted line `No model calls yet` replaces Model, Tokens, Cache and Cost. A member with calls but no price shows `Cost  Not priced` in muted. If neither repo nor branch is known, one muted line `No repo or branch` appears. If only one of them is known, the other line is left out.
- **Placement**: the facts block goes last, after the queue line, with a blank row before it. The task and todos stay the card's lead.

```text
2 messages queued

Model    claude-opus-4-1
Tokens   12.4k in · 3.1k out
Cache    1.2M read · 84.0k write
Cost     $1.24
Session  1h 12m
Repo     cypher-asi/aura-harness
Branch   aura/member-card-rus486
```

Labels are `muted` and padded to one column. Values are `text`, and placeholders are `muted`. Every line is cut to the card width with `truncate_line`.

## Part 1: carry the session start to the UI

- In `aura-ui/src/events/views/usage.rs`, add `started_ms: Option<u64>` to `SessionTotals` (default `None`).
- In `aura-ui-terminal/src/app/hud/mod.rs`, add `started_ms: Option<u64>` to `SessionStats`. `restore` sets it. It keeps `compactions` when the totals are for the same session (same `Some` start), and resets them only for a new session. Without that, re-syncing at turn end would clear the `/context` compaction count.
- In `aura-app/src/event_loop/hud.rs`, `session_totals(usage)` becomes `session_totals(usage, started_ms)`. Update every caller: `send_session`, `send_session_of` (the checkpoint's `started_ms`), and `cloud/submit.rs::copied_session` (the copy's `started_ms`).
- After a local turn, `handlers/mod.rs::handle_agent_success` sends `SetSessionTotals` for the session, after `keep` has added the turn's usage. A member spawned during this run then gets its start without anyone opening its chat. Cloud turns already do this.
- On a session reset, send zeroed totals with the new start. This covers `handlers/session.rs::handle_new_session` and `inbox/fresh.rs::told` (a fresh task); for a cloud agent with no idle session, use `now_ms()`. Today the UI keeps the old session's numbers after a reset, so this also fixes `/cost` after a new session.
- At startup, members not on screen get their totals as they already get their todos. In `aura-agent/src/checkpoint.rs`, replace `load_current_todos` with `load_current_at_rest`, which returns `{ started_ms, todos, usage }` and still skips the conversation. `event_loop/member_todos.rs` then sends `SetTodos` and `SetSessionTotals` from the idle session or that summary. Update its module doc. If `checkpoint.rs` would pass 500 lines, move its tests into a `checkpoint/tests.rs`.

## Part 2: the card model in `aura-ui`

Turn `member_card.rs` into `member_card/mod.rs`, `member_card/usage.rs` and `member_card/tests.rs` so each file stays under 500 lines.

- `MemberUsage` holds `models`, the four token counts, `cost: Option<String>` (already formatted, so the card stays `Eq`) and `started_ms`.
- `MemberCard` gets `usage: Option<MemberUsage>` (set through `with_usage`, so existing `new` callers are unchanged) and `workspace: Option<WorkspaceView>` (taken from the member's row in `new`).
- `MemberCard::facts(now_ms) -> Vec<MemberFact>` returns the lines in order. `MemberFact` has an optional label, a value and a muted flag; the placeholder rules above live here, in one place.
- Add `format_duration(seconds)` (`45s`, `3m 05s`, `2h 10m`) to `aura-ui/src/format.rs`. Point `aura-ui-terminal/src/canvas/run.rs::duration` at it so the two stay the same.

## Part 3: draw it in the terminal, and so in the desktop

- In `renderer/member_card.rs`, build `MemberUsage` from `hud.stats`: `None` when there is no HUD or `calls == 0`, cost from `cost_label()`. Pass it to the card with `with_usage`. `card_lines` gets `now_ms` (from `aura_core_types::time::now_ms()` in `render`, fixed in tests) and adds the facts block. Update the module's ASCII sketch.
- Update the `MemberCard` entry in `docs/design-system.md` and the member-card section of `aura-ui-terminal/STYLEGUIDE.md`.

## Tests

- `aura-ui`: facts for a full card, with the right order and text. Placeholders: no usage, unpriced, no workspace, branch only, no start. `Model` vs `Models`. Session time from a fixed `now_ms`. `format_duration` at its boundaries.
- `aura-ui-terminal` hud tests: `restore` keeps `started_ms`, and keeps compactions only for the same session.
- `aura-ui-terminal` `renderer/tests/member_card.rs`: RUS433 gets totals, a start and a workspace, and its card shows the model, `12.4k in · 3.1k out`, the cache line, the cost, `Session` and the repo and branch. REV1 shows `No model calls yet` and `No repo or branch`.
- `aura-desktop` `shell/snapshot/member_card.rs`: the worker's card shows the new lines on the grid, an idle member shows the placeholders, and `same_both_ways` still holds.
- `aura-agent`: `load_current_at_rest` reads the start, todos and usage, and returns `None` with no checkpoint or an unknown version.
- `aura-app`: `session_totals` carries the start. `member_todos` sends totals for a member at rest, using the existing loop test support if there is any; otherwise test the pure collection step.

## Checks and shipping

From `repos/aura-harness`, run:

- `cargo fmt`
- `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-desktop -p aura-app -p aura-agent --all-targets -- -D warnings`
- `cargo test` for those crates
- `bash scripts/check_file_size.sh`

Add the changelog entry as `repos/aura-harness/changelog.d/<branch-last-part>.md`, then ship with `git_ship`.
