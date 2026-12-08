---
name: Private attachment transport
overview: Keep private Blob credentials on the trusted hub. Deliver authorized bytes through existing workspace placement rather than sharing a path or a token.
created_at: 2026-12-07T15:32:01Z
author: 688d699b5b536af6ee4915fed710ab7f392797ee0b2ce3caad29e89e59e18ed5
model: chatgpt/gpt-6.2-astra
machine: aura-rus648-688d
todos:
- id: blob
  content: Add private Blob storage and legacy recovery.
  status: pending
- id: inbox
  content: Wire authorized grants and delivery into inbox messaging.
  status: pending
- id: failure
  content: Make failed uploads explicit and retryable.
  status: pending
- id: verify
  content: Verify cross-checkout behavior and document provisioning.
  status: pending
---

# Private attachment transport

Keep private Blob credentials on the trusted hub. Deliver authorized bytes through existing workspace placement rather than sharing a path or a token.

## Todos

- [ ] Add private Blob storage and legacy recovery.
- [ ] Wire authorized grants and delivery into inbox messaging.
- [ ] Make failed uploads explicit and retryable.
- [ ] Verify cross-checkout behavior and document provisioning.

<!-- end of generated header: edit below -->

## Delivery
Track per-agent grants on the hub; assignments inherit sender-authorized attachments and forwards select authorized references. Carry references through the inbox and queue to local or cloud workspace delivery.
## Recovery and verification
Keep the original local copy for retry, require durable upload before sending, and document operator configuration. Test delivery and denial offline and distinguish these checks from a deployed Blob smoke test.
