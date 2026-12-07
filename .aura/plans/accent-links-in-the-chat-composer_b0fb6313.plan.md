---
name: Accent links in the chat composer
overview: Color recognized links in the draft using the theme accent without changing the editable text or what gets sent.
created_at: 2026-12-07T03:52:16Z
author: 133f1a14f5e95b5414007a8059768116bab7eeb3d13635643234edf798102bdc
model: chatgpt/gpt-6.2-astra
machine: aura-rus640-133f
todos:
- id: ranges
  content: Expose source ranges using existing link recognition and mention resolution.
  status: pending
  phase: Implementation
- id: render
  content: Apply theme accent to those ranges in the shared composer rendering path.
  status: pending
  phase: Implementation
- id: verify
  content: Add regression coverage and changelog, run checks, and ship.
  status: pending
  phase: Verification
---

# Accent links in the chat composer

Color recognized links in the draft using the theme accent without changing the editable text or what gets sent.

## Todos

- [ ] Expose source ranges using existing link recognition and mention resolution.
- [ ] Apply theme accent to those ranges in the shared composer rendering path.
- [ ] Add regression coverage and changelog, run checks, and ship.

<!-- end of generated header: edit below -->

## Recognize links in the original text
The terminal and desktop share styled draft rows produced by `renderer/input/mod.rs`. In `aura-ui-terminal`, reuse the link rules in `renderer/markdown/inline.rs` and the existing mention and channel resolution rather than introducing a second URL or path scanner. Produce byte ranges in the original draft, not offsets in rendered Markdown: a labeled link must still show its brackets and destination while editing.

## Apply color before wrapping
In `renderer/input/spans.rs`, change only the foreground of recognized ranges in `chat_spans`. Keep existing chip decorations and plan-word styling outside links, and leave the selection, caret, IME, and send paths unchanged. Verify that `renderer/input/native.rs` carries the foreground through to the desktop painter.

## Verify and ship
Add regression tests comparing the accented text with recognized targets, including resolved mentions, picked versus unpicked channels, URLs with punctuation, labeled links, and file references. Exercise a pasted draft and an edit that breaks a link; check Unicode text, selection, caret and sent content. Add the project changelog fragment, run formatting, crate tests and all-target Clippy with warnings denied, then ship through the merge queue.
