---
name: Verify Render service access
overview: Check authenticated read access to each service without changing either deployment.
created_at: 2026-12-07T00:47:57Z
author: d56201e2febbafd13b042e87eb834dfa290d5ed589bb7d75d49058cb732b5985
machine: local
todos:
- id: identify
  content: Identify both target services and the configured Render authentication method.
  status: in_progress
- id: verify
  content: Read each service through Render and report the result or blocker.
  status: pending
---

# Verify Render service access

Check authenticated read access to each service without changing either deployment.

## Todos

- [~] Identify both target services and the configured Render authentication method.
- [ ] Read each service through Render and report the result or blocker.

<!-- end of generated header: edit below -->

## Evidence of access
Use an existing Render CLI session or configured API key to identify both services and read each service’s metadata. Match names against project references such as `docs/monorepo.md`; a public health response alone does not prove authenticated access. Report the result per service, distinguishing missing credentials from a denied request. Do not print credentials or change repository or deployment settings.
