---
name: Triple channel transcript side padding
overview: Increase padding on each side from 3 to 9 columns at normal widths and from 1 to 3 below 40 columns, leaving the avatar-to-message gap and vertical spacing unchanged.
created_at: 2026-12-07T00:34:48Z
author: f12ca6b8d33452b5567b9a2c5afdd914fb8f445910fc79dbc90de5d5498e0572
model: chatgpt/gpt-6.2-astra
machine: aura-rus630-f12c
todos:
- id: inset
  content: Adjust only the channel transcript’s horizontal inset.
  status: pending
  phase: Layout
- id: wrap
  content: Verify wrapping and avatar placement at narrow and normal widths.
  status: pending
  phase: Verification
- id: ship
  content: Run crate checks, record the change and ship.
  status: pending
  phase: Delivery
---

# Triple channel transcript side padding

Increase padding on each side from 3 to 9 columns at normal widths and from 1 to 3 below 40 columns, leaving the avatar-to-message gap and vertical spacing unchanged.

## Todos

- [ ] Adjust only the channel transcript’s horizontal inset.
- [ ] Verify wrapping and avatar placement at narrow and normal widths.
- [ ] Run crate checks, record the change and ship.

<!-- end of generated header: edit below -->

## Channel layout
In `repos/aura-harness/crates/ui/aura-ui-terminal/src/renderer/chat_panel/text_area.rs`, change only `channel_text_area` and its channel-specific constants and documentation. Apply padding to the body before the avatar gutter is allocated, retaining a fallback for panes too small to accommodate the padding and readable text. Leave agent, terminal, composer and drawer geometry alone.

## Verification and delivery
Update the geometry expectations in `text_area.rs` and `renderer/tests/channel_chat_insets.rs`. Render a long message at normal and narrow widths, checking wrap boundaries, continuation alignment and that the final words remain visible. Review any affected channel snapshots, run the terminal crate tests, formatting and Clippy, add the project changelog fragment and ship through the merge queue.
