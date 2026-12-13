---
name: Private desktop chat previews
overview: Distinguish local render references from portable private media and exercise the authorized fetch path without live assets.
created_at: 2026-12-13T17:53:09Z
author: 545dc48270a053c7bd1e3e6f143be0f211e75c1cfaae26a4598ef7fa7d41e574
model: chatgpt/gpt-6.3-astra
machine: aura-rus940-545d
todos:
- id: local
  content: Distinguish local media in desktop chat.
  status: pending
- id: proof
  content: Prove private retrieval and preview with disposable fixtures.
  status: pending
- id: checks
  content: Check and queue the change.
  status: pending
---

# Private desktop chat previews

Distinguish local render references from portable private media and exercise the authorized fetch path without live assets.

## Todos

- [ ] Distinguish local media in desktop chat.
- [ ] Prove private retrieval and preview with disposable fixtures.
- [ ] Check and queue the change.

<!-- end of generated header: edit below -->

## Decision
Keep publication explicit. Mark local media paths as local-only instead of promising remote playback. Use the existing authenticated media link for cross-device access.
## Verification
Exercise the desktop message and click path with synthetic data. Use a disposable loopback store and separate directories to test allowed and denied retrieval after producer deletion. Run checks and ship.
