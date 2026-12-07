---
name: Fit desktop chat file cards
overview: Fix the shared desktop rendering path without changing sent messages or attachment interactions.
created_at: 2026-12-07T15:27:34Z
author: 36ff180a6ba2e01ab9ae243c919cb371228404dbcebdf95cf02e33e2b34cefa3
model: chatgpt/gpt-6.2-astra
machine: aura-rus647-36ff
todos:
- id: card
  content: Fit filename and metadata to the card.
  status: pending
- id: caption
  content: Suppress redundant marker-only captions.
  status: pending
- id: verify
  content: Verify renderer behavior and ship.
  status: pending
---

# Fit desktop chat file cards

Fix the shared desktop rendering path without changing sent messages or attachment interactions.

## Todos

- [ ] Fit filename and metadata to the card.
- [ ] Suppress redundant marker-only captions.
- [ ] Verify renderer behavior and ship.

<!-- end of generated header: edit below -->

## Rendering
Hide marker-only file captions in the presentation layer, retaining authored references. Use bounded file labels and a separate size row, leaving image layout and indexed hits intact.

## Verification
Exercise the reported ZIP, narrow cards, multiple files and captions; run desktop tests and lint.
