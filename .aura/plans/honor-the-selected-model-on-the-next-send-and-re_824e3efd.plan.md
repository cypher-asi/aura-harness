---
name: Honor the selected model on the next send and retry
overview: Resolve model selection for the target chat at dispatch time, and verify the provider request rather than the picker label. Keep changing a model separate from starting or retrying work.
created_at: 2026-12-06T16:40:41Z
author: bb4b2791acb266c7264dd65e0f9a343f83f59994150cd99689befa1e09d7db8b
model: chatgpt/gpt-6.2-astra
machine: aura-rus623-bb4b
todos:
- id: reproduce
  content: Reproduce the send and continuation with request capture.
  status: pending
  phase: Diagnosis
- id: resolve
  content: Unify scoped model resolution across local and cloud dispatch.
  status: pending
  phase: Implementation
- id: context
  content: Expose the effective model to the coordinator and cover hold and override behavior.
  status: pending
  phase: Implementation
- id: ship
  content: Run gates, add the changelog fragment, and ship with evidence.
  status: pending
  phase: Verification
---

# Honor the selected model on the next send and retry

Resolve model selection for the target chat at dispatch time, and verify the provider request rather than the picker label. Keep changing a model separate from starting or retrying work.

## Todos

- [ ] Reproduce the send and continuation with request capture.
- [ ] Unify scoped model resolution across local and cloud dispatch.
- [ ] Expose the effective model to the coordinator and cover hold and override behavior.
- [ ] Run gates, add the changelog fragment, and ship with evidence.

<!-- end of generated header: edit below -->

## Where selection diverges
In `repos/aura-harness/crates/surface/aura-app/src/event_loop`, `handlers/models.rs` changes the loop’s model selection. Local turns copy that selection into the hub base, but `subagents/setup.rs` can replace it with a permanent definition’s model. Cloud user sends in `cloud/submit/mod.rs` instead read the picker directly; `AgentHub::cloud_turn` builds a reusable request without a model. These paths can disagree. Trace the held continuation through `recover::retry_now_for` and capture the outgoing request before changing either path.

## Resolve for the receiving chat
Use one precedence rule for user sends and continuations: an explicit member choice wins for that member; otherwise use the channel selection, falling back to existing defaults when neither was selected. Treat the coordinator picker as the channel choice. Keep other channels, independent chats, Gate and comparison runs isolated. Use the resolved model for provider selection, plan-link checks and model limits; never substitute a billed route because a selected plan is unavailable. Supply the resolved provider-qualified model and selection scope in the coordinator’s turn context rather than relying on chat history.

## Retry existing work exactly once
Changing the picker should not dispatch a turn, reopen a session or clear a hold. Resolve again when the existing retry path claims the held work. Keep its agent ID, history, outstanding assignments and queue, and leave an already-running request alone.

## Evidence and delivery
Extend the app’s held-member and routing fixtures with deterministic recording providers and captured cloud requests. Start on Claude, produce a plan limit, select Astra and inspect the next send and held continuation, including call count, prior history and pending work. Cover a pinned sibling, an unrelated channel, coordinator context and absence of paid calls. Run focused regressions, affected-crate tests and Clippy with warnings denied, formatting and file-size checks. Add the project changelog fragment and ship with the exact gate results.
