---
name: Server-authoritative Boxd activation
overview: Remove desktop build selection and require a tenant-bound server release and the API's private Boxd account. Keep operations without safe server bindings unavailable instead of using local credentials.
created_at: 2026-12-13T17:38:41Z
author: a7380a7c24836c7a4ccd534a3e9dfa5c6a89426c3dd71ba30ea6c61b50286622
model: chatgpt/gpt-6.3-astra
machine: aura-rus941-a738
todos:
- id: wire
  content: Define server-selected activation.
  status: pending
- id: desktop
  content: Remove local activation inputs and stale messages.
  status: pending
- id: fleet
  content: Trace and secure the direct fleet entry points.
  status: pending
- id: server
  content: Bind activation to server releases and verify fixtures.
  status: pending
- id: ship
  content: Document, test and ship.
  status: pending
---

# Server-authoritative Boxd activation

Remove desktop build selection and require a tenant-bound server release and the API's private Boxd account. Keep operations without safe server bindings unavailable instead of using local credentials.

## Todos

- [ ] Define server-selected activation.
- [ ] Remove local activation inputs and stale messages.
- [ ] Trace and secure the direct fleet entry points.
- [ ] Bind activation to server releases and verify fixtures.
- [ ] Document, test and ship.

<!-- end of generated header: edit below -->

## Decisions
Use an empty activation request and a trusted server release record scoped to the signed-in tenant. Validate the private role and provenance on the server. Never relay arbitrary Boxd commands or credentials. Audit the remaining direct cloud entry points and separate unsupported provisioning from activation.
## Verification
Exercise disposable fixtures for conflicting desktop inputs, absent releases, tenant isolation, visibility and redaction. Document the rollout dependencies and ship without live operations.
