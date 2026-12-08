---
name: Keep ordinary Swarm clicks on Swarm
overview: Reproduce the unintended Chat transition with a routed pointer event, then fix the handler responsible without disabling Swarm navigation.
created_at: 2026-12-07T00:30:48Z
author: c94abeec3ae3d167c74e42393d3e7a525e4c2a974525f57533950eee6a459a79
model: chatgpt/gpt-6.2-astra
machine: aura-rus629-c94a
todos:
- id: reproduce
  content: Reproduce a mistaken transition through the input router on a fresh task branch.
  status: pending
  phase: Diagnosis
- id: fix
  content: Fix the incorrect dispatch and cover ordinary clicks and intentional controls.
  status: pending
  phase: Implementation
- id: ship
  content: Run relevant checks, add the changelog fragment, and ship via merge queue.
  status: pending
  phase: Verification
---

# Keep ordinary Swarm clicks on Swarm

Reproduce the unintended Chat transition with a routed pointer event, then fix the handler responsible without disabling Swarm navigation.

## Todos

- [ ] Reproduce a mistaken transition through the input router on a fresh task branch.
- [ ] Fix the incorrect dispatch and cover ordinary clicks and intentional controls.
- [ ] Run relevant checks, add the changelog fragment, and ship via merge queue.

<!-- end of generated header: edit below -->

## Reproduce the click
The Swarm list deliberately opens chats for agent and channel rows, but its renderer registers both lines across the full row width. That makes whitespace beside a label a useful reproduction candidate, not proof of the cause. In `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/tests/swarm_tab.rs`, render a channel, send press and release through `App::handle_mouse`, and compare whitespace beside a row, empty space below the list, and an actual agent label. If the terminal route stays on Swarm, exercise the same coordinates through the desktop shell pointer harness, including the transition from Chat to Swarm.

## Correct the first wrong dispatch
Follow the failing press or release through `app/mouse.rs` to its first incorrect target. If row bounds are the cause, narrow the navigation hit region in `renderer/swarm` and `app/swarm/pointer.rs` to the visible target rather than disabling row actions. If the desktop shell claims the click first, fix that routing layer instead. Keep list folds, view switches, canvas pan, intentional agent links, and explicit Chat navigation working.

## Verify and ship
Keep the failing input sequence as a regression test with a positive control for intentional navigation. Run the relevant Swarm and pointer tests, affected crate tests, formatting and Clippy. Add the project changelog fragment and submit via `git_ship`.
