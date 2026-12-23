---
name: Group archive recovery bursts
overview: Recognize the current managed recovery warning and show one brief summary for adjacent matching posts. Keep all member details in the existing expanded view.
created_at: 2026-12-23T16:22:24Z
author: 80417e17bb570199cb1182c2f3a72c089978e79ceeb27ea535aacddeaf0c4fda
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-39
todos:
- id: render
  content: Add current notice recognition and grouped projection.
  status: pending
- id: verify
  content: Test and lint the shared view, then ship.
  status: pending
---

# Group archive recovery bursts

Recognize the current managed recovery warning and show one brief summary for adjacent matching posts. Keep all member details in the existing expanded view.

## Todos

- [ ] Add current notice recognition and grouped projection.
- [ ] Test and lint the shared view, then ship.

<!-- end of generated header: edit below -->

## Decisions
Group only matching warnings close in time after merging visible channel history. A reply, unrelated message or different recovery outcome breaks the group. Recompute from original posts for replay and new arrivals. Ctrl+O restores each original message.
## Verification
Exercise the three screenshot members, incremental arrivals, narrow width, expansion, boundaries and replay with local fixtures. Run crate tests and lint before queuing.
