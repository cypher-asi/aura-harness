---
name: Responsive coordinator mail
overview: Give coordinators an immediate, correlated delivery receipt and let members answer during work without closing the assignment. Explain archived targets without restoring them.
created_at: 2026-12-13T07:31:09Z
author: 331581c8dbd692c2057f7484f54a0d03e9d53c98f9874422740acf82a1d4dcf1
model: chatgpt/gpt-6.3-astra
machine: aura-rus934-3315
todos:
- id: receipt
  content: Add delivery receipts, busy routing and scoped archived target diagnostics.
  status: pending
- id: answer
  content: Handle correlated early replies locally and from cloud members without double answering.
  status: pending
- id: verify
  content: Measure disposable scenarios, run checks and ship.
  status: pending
---

# Responsive coordinator mail

Give coordinators an immediate, correlated delivery receipt and let members answer during work without closing the assignment. Explain archived targets without restoring them.

## Todos

- [ ] Add delivery receipts, busy routing and scoped archived target diagnostics.
- [ ] Handle correlated early replies locally and from cloud members without double answering.
- [ ] Measure disposable scenarios, run checks and ship.

<!-- end of generated header: edit below -->

## Failure paths
ENG243: `clean_noop` counts as shipping, not proof the coordinator received the final notice. Archived members drop out of the peer circle, while final replies travel separately through the saved inbox. REN15: a new subject normally queues behind a running turn. Even injected mail waits for the next input drain, and answers normally wait for turn end. These are source traces, not live session observations.

## Decisions
Use the existing inbox id and delivery mode. Report accepted for delivery or queued, with explicit pending status until the member can read it; do not imply a running tool was interrupted. Default coordinator text questions to steering for members. Preserve explicit queue, file handling, stops and ordinary peer semantics. Give members a precise reply instruction using a reserved subject with the request id so it also crosses existing cloud mail. Validate sender, recipient and open request under the inbox lock, consume only that request and deliver a non-recursive reply. Keep the final assignment report independent. Use the existing scoped archived member lookup to explain failed sends and point to the last report or restoration.

## Verification
Exercise the tool and disposable channel inbox with a blocked turn, early response, duplicate, queue override and archive race. Measure receipt and reply latency separately from the next model step. Run focused Rust tests, formatting and Clippy, add the changelog and ship. No live sessions or paid resources.
