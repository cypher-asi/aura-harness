---
name: Provision private attachment storage on the hub
overview: Close the gap between the mandatory private upload backend and installs that have never been given its credential.
created_at: 2026-12-08T01:12:40Z
author: 48943621535310b5efe82f049cd636349775164af7ca5e82b8a8489799956d0a
model: chatgpt/gpt-6.2-astra
machine: aura-rus703-4894
todos:
- id: install
  content: Add restricted credential installation and wire the operator command.
  status: pending
- id: cover
  content: Test provisioning and staging; document upgrade steps.
  status: pending
---

# Provision private attachment storage on the hub

Close the gap between the mandatory private upload backend and installs that have never been given its credential.

## Todos

- [ ] Add restricted credential installation and wire the operator command.
- [ ] Test provisioning and staging; document upgrade steps.

<!-- end of generated header: edit below -->

## Credential boundary
The send path stages into the registry data directory before submitting work. The reader expects a restricted file beside `uploads`; the previous release added the lookup but no installer. Provide an explicit, no-clobber hub operator command reading a secret stream, never an ambient worker or app variable. Reuse validation and retry failed initialization.

## Verification
Exercise missing-file staging and a provisioned disposable hub, validate a private PUT against loopback, and document the one-time rollout for upgraded hubs.
