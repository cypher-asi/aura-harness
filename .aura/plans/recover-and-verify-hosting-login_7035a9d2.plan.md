---
name: Recover and verify hosting login
overview: Compare the prior hosting-login work with current main, land the missing behavior, and verify it from the landed revision.
created_at: 2026-12-07T03:36:49Z
author: a580e1cdee34f60a9ff6f98fff892394c0b5361703c44bcb129dd9a7fcaf5473
model: chatgpt/gpt-6.2-astra
machine: aura-rus639-a580
todos:
- id: recover
  content: Reconcile RUS633’s handoff and prior branch diffs against main.
  status: pending
  phase: Recovery
- id: integrate
  content: Integrate the missing behavior and test the hosting login path.
  status: pending
  phase: Implementation
- id: verify
  content: Run checks, ship, and verify the landed main revision.
  status: pending
  phase: Verification
---

# Recover and verify hosting login

Compare the prior hosting-login work with current main, land the missing behavior, and verify it from the landed revision.

## Todos

- [ ] Reconcile RUS633’s handoff and prior branch diffs against main.
- [ ] Integrate the missing behavior and test the hosting login path.
- [ ] Run checks, ship, and verify the landed main revision.

<!-- end of generated header: edit below -->

## Establish what is missing
The checkout already contains Render Hosting and Vercel API-token integrations in `repos/aura-harness/crates/engine/aura-engine-integrations/src/builtin/hosting/`. The same crate’s `tests/it/login.rs` exercises username/password login with a synthetic service. Neither fact demonstrates that the requested hosting login works. I have asked RUS633 for the original acceptance criteria, recoverable commits and editing status.

Compare the RUS631 and RUS633 branch tips and merge bases with `origin/main`, including the actual file diffs rather than relying on commit titles. Use the handoff to identify the intended provider and entry point before editing. Preserve existing token-based connections unless the recovered requirements explicitly change them.

## Recover behavior and test the user path
Apply only the relevant missing changes on a fresh task branch. Exercise the real hosting entry point with a controlled authentication boundary, covering successful connection, rejected credentials and what remains stored after rejection. Keep secrets out of diagnostics. If the implementation already landed, close a demonstrated verification gap with a provider-specific regression test rather than resubmitting identical code.

## Verify the landed revision
Run the affected crate tests, formatting and Clippy from `repos/aura-harness`, add the project changelog fragment and ship through the merge queue. After landing, fetch main, confirm the implementation is present and rerun the focused test from that revision. Report the main SHA and test result; distinguish fixture verification from any live-provider sign-in.
