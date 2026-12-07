---
name: Keep the empty channel welcome across refresh
overview: Reproduce the new channel’s coordinator chat across the post-create command sequence, then fix the transition that removes its ASCII welcome before there is anything to read.
created_at: 2026-12-07T03:17:50Z
author: 246634b4020c0cfd2d5ce9df22183964664624b4ff69edcb8c1233602f0af2d2
model: chatgpt/gpt-6.2-astra
machine: aura-rus638-2466
todos:
- id: reproduce
  content: Reproduce the first failing post-create frame with a deterministic test.
  status: pending
  phase: Diagnosis
- id: fix
  content: Fix the proven transition and check the first real message replaces the welcome.
  status: pending
  phase: Implementation
- id: ship
  content: Verify the affected crate, record the change and ship.
  status: pending
  phase: Verification
---

# Keep the empty channel welcome across refresh

Reproduce the new channel’s coordinator chat across the post-create command sequence, then fix the transition that removes its ASCII welcome before there is anything to read.

## Todos

- [ ] Reproduce the first failing post-create frame with a deterministic test.
- [ ] Fix the proven transition and check the first real message replaces the welcome.
- [ ] Verify the affected crate, record the change and ship.

<!-- end of generated header: edit below -->

## Reproduce the frame change
The existing renderer test opens an already-listed channel and draws one frame. It misses the refresh after creation. In `repos/aura-harness`, `crates/surface/aura-app/src/event_loop/channels/handlers.rs` opens the fresh coordinator, and `event_loop/tests/agent_selection.rs` shows that its posts arrive before its conversation. Trace that command stream through the settled frame, including any follow-up status commands. Use it in `crates/ui/aura-ui-terminal/src/renderer/tests/channel_welcome.rs` to identify the first frame that loses the banner. If only the hosted desktop reproduces it, use its existing `shell/snapshot/screens.rs` welcome fixture instead.

## Fix the transition, not the artwork
Inspect the failing frame against `renderer/chat_panel/mod.rs`: waiting for history, an empty pane, and visible chat are distinct paths. Correct the state or rendering decision demonstrated by the reproduction. Keep the welcome derived from the open coordinator’s empty chat; do not persist a greeting, pin an overlay, or hide incoming messages. Keep creation code unchanged unless the trace implicates it; coordinate with RUS637 before touching a shared creation path.

## Verification and delivery
Assert that the banner and welcome survive the empty refresh and that the first real message replaces both. Exercise this with explicit commands and draws, without sleeps. Run the affected crate’s tests, formatting check and Clippy, add the project changelog fragment, and ship through the merge queue.
