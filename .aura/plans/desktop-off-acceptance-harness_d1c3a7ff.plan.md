---
name: Desktop-off acceptance harness
overview: Run a disposable offline scenario and targeted Rust fixture checks without provisioning resources.
created_at: 2026-12-13T05:45:50Z
author: 2e431d158ac1fb16bf48219b47e8d4d6e6660b2791c298c3ddede7f1f8e99a5e
model: chatgpt/gpt-6.3-astra
machine: aura-eng233-2e43
todos:
- id: build
  content: Implement the runner and evidence labels.
  status: pending
- id: test
  content: Test success, failure and cleanup, then ship.
  status: pending
---

# Desktop-off acceptance harness

Run a disposable offline scenario and targeted Rust fixture checks without provisioning resources.

## Todos

- [ ] Implement the runner and evidence labels.
- [ ] Test success, failure and cleanup, then ship.

<!-- end of generated header: edit below -->

## Evidence
Separate the simulated lifecycle from exact production-code fixture tests. Neither constitutes a live deployment. Reject missing checks, timeouts and duplicate execution.
## Isolation
Use temporary state, offline Cargo and bounded process-group cleanup. Verify failure paths and queue the script with its changelog.
