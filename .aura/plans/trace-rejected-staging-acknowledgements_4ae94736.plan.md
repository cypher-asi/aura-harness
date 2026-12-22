---
name: Trace rejected staging acknowledgements
overview: Preserve the desktop request reference through staging checks without reflecting response content or enabling an unverified runner.
created_at: 2026-12-22T21:34:47Z
author: f2e8851ebf8ba574b49da20390bfc0040d24db355326490adbaa151d866cfdf9
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-52
todos:
- id: trace
  content: Keep the request trace through stage acknowledgement validation.
  status: pending
- id: tests
  content: Cover malformed acknowledgements, redaction and fail-closed behavior.
  status: pending
- id: docs
  content: Document recovery and trace handling.
  status: pending
- id: checks
  content: Run crate checks and queue the patch.
  status: pending
---

# Trace rejected staging acknowledgements

Preserve the desktop request reference through staging checks without reflecting response content or enabling an unverified runner.

## Todos

- [ ] Keep the request trace through stage acknowledgement validation.
- [ ] Cover malformed acknowledgements, redaction and fail-closed behavior.
- [ ] Document recovery and trace handling.
- [ ] Run crate checks and queue the patch.

<!-- end of generated header: edit below -->

## Implementation
Keep the locally generated trace paired with the pinned response. Use fixed stage-specific advice on HTTP 200 validation failures and distinguish local expiry. Leave non-success refusals and preflight checks intact.
## Verification
Exercise malformed and mismatched replies with synthetic secrets and confirm that staging never enables the successor on failure. Document recovery, run the cloud crate checks and queue the patch.
