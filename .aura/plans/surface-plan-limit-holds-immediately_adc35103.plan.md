---
name: Surface plan-limit holds immediately
overview: When a channel member stops on a plan limit only the user can lift, post one channel alert at once per account and limit window and give the coordinator a harness notice at the same moment. Members who join the same window are added silently, and the alert's record clears at the reset.
created_at: 2026-12-07T18:23:13Z
author: 738f443f08af92dd40713152f6893f946e9b308cdd7d9f7650d8573637f94fe1
model: claude/claude-opus-5-5
machine: aura-rus659-738f
todos:
- id: state
  content: 'Add coordinator_view/plan_holds.rs: HoldKey, OpenHold, PlanHolds join/take_reset/worked, alert and notice text, with unit tests in plan_holds_tests.rs'
  status: pending
- id: wire
  content: Wire note into note_hold (non-fixable plan limits, immediate) and hold_turn (owing nothing), reset_due into tick_at, worked into model_worked; add PlanHolds to Coordinated
  status: pending
- id: itests
  content: 'Integration tests: first hold posts and notifies at once, second member joins silently, reset clears and drops the queued notice; fix held_members and managed_members tests'
  status: pending
- id: docs
  content: Document in docs/agents.md and update invariants; changelog entry
  status: pending
- id: gates
  content: fmt, clippy -D warnings, aura-app tests, file-size check, git_ship
  status: pending
---

# Surface plan-limit holds immediately

When a channel member stops on a plan limit only the user can lift, post one channel alert at once per account and limit window and give the coordinator a harness notice at the same moment. Members who join the same window are added silently, and the alert's record clears at the reset.

## Todos

- [ ] Add coordinator_view/plan_holds.rs: HoldKey, OpenHold, PlanHolds join/take_reset/worked, alert and notice text, with unit tests in plan_holds_tests.rs
- [ ] Wire note into note_hold (non-fixable plan limits, immediate) and hold_turn (owing nothing), reset_due into tick_at, worked into model_worked; add PlanHolds to Coordinated
- [ ] Integration tests: first hold posts and notifies at once, second member joins silently, reset clears and drops the queued notice; fix held_members and managed_members tests
- [ ] Document in docs/agents.md and update invariants; changelog entry
- [ ] fmt, clippy -D warnings, aura-app tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## Why the user heard late

The hold is detected in `recover::hold_turn`, which `lifecycle.rs` calls for local turns and `cloud/ended.rs` calls for cloud turns. It then calls `coordinator_view::troubles::note_hold`. For a plan limit only the user can lift (every account spent, or a local member), that function:

- waits each line [`GATHER`] (15 s) per channel, then posts "Members held until you act" under the coordinator's name, so it lands in the coordinator's chat under whatever turn ran last;
- sends the coordinator nothing ("trouble it can't fix goes to its channel, which wakes no model"), so the coordinator never flagged it;
- stays silent for a member that owes no report. `hold_turn` fails such a member "as before", so the first alert comes only after someone later assigns it work and it hits the same limit. That matches "only after someone runs into it later".
- keys its dedupe on the member, not the account, so holds more than 15 s apart make separate posts.

## Design

A new module, `coordinator_view/plan_holds.rs`, keeps one **open hold** per channel, account set and limit window (`HoldKey { channel_id, accounts, window }`). It records the members, the first reason and the reset time in ms (`now + reset_in(why)`). The state is pure and tested without a clock:

- `join(key, coordinator, member, why, now)` returns `Opened(hold)` for the first member, `Joined` for a new member, or `Known` for one already listed. A hold whose reset has passed is replaced, so the next window alerts again.
- `take_reset(now)` removes the holds whose reset has passed.
- `worked(member)` takes the member off its holds once a model call of its own works. A hold with no reset (a credit limit) ends then.

The async glue `plan_holds::note(state, member, why, owes)` runs from `note_hold`. It handles every non-fixable `Trouble::PlanLimit` with no gather window, and it also runs from `hold_turn` for a member that owes nothing, which is not held but is listed as stopped. On `Opened` it does two things at once:

- It posts in the channel with `post_note`. The post names the account, the window, the held (and stopped) members, when the limit resets (or that the error names no reset), and the options: link another account of that plan, allow zOS credits, or wait.
- It sends the coordinator a `Notice` with a prompt (a harness notice) on topic `plan-limit:<channel>:<accounts>:<window>`. The notice says the user was told, not to retry before the reset, and to use `manage_members` `fallback_zos` with `user_approved` if the user allows credits.

`recover::tick_at`, which runs every minute, calls `plan_holds::reset_due(state, now)`. For each hold whose reset has passed, the hold is cleared and the coordinator gets a chat-only line on the same topic, which drops the notice if it still waits in the queue. `recover::model_worked` calls `worked`.

A plan limit the coordinator can fix (a cloud member while another account has room) keeps the existing troubles path. Sign-in holds are unchanged.

## Decisions

- The channel alert is a post authored by the coordinator, as before. `PostAuthor` has no system author, and adding one would change the store and UI.
- Signing in or linking an account does not clear an open hold: a member held again on the same account in the same window is not news. Only the reset clears it, or, for a hold with no reset, a member's own model call working.
- Fixable plan limits (another account has room) stay the coordinator's alone. The user isn't asked to act on what a retry fixes.
- No channel post when a limit resets, because the held members carry on by themselves. Only the coordinator's queued notice is dropped, with a line in its chat.

## Docs

Add a "Members held on a plan limit" section to `docs/agents.md` and update the invariants in `troubles.rs` and `coordinator_view/mod.rs`.
