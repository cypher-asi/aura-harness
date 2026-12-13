---
name: Verify deployed hub lifecycle
overview: Check the production revision and access before using any disposable resources.
created_at: 2026-12-13T04:26:58Z
updated_at: 2026-12-13T04:27:38Z
author: 115b7f24affaec8666aa63524b314fcc24a0d1d7ea04134917ac48aad7fab070
model: chatgpt/gpt-6.3-astra
machine: aura-rus920-115b
todos:
- id: access
  content: Check production deployment and access with RUS915.
  status: pending
- id: verify
  content: Run §13 if safe, otherwise report missing prerequisites.
  status: pending
---

# Verify deployed hub lifecycle

Check the production revision and access before using any disposable resources.

## Todos

- [ ] Check production deployment and access with RUS915.
- [ ] Run §13 if safe, otherwise report missing prerequisites.

<!-- end of generated header: edit below -->

## Read-only checks
Check RUS915's PR #1044 against main and the production deployment. A successful Vercel preview and a healthy `/health/ready` are not proof that production has the change or the right key. Confirm the production operator has deployed C33 with the private build holder account's member key, without collecting credentials in chat.

## Safe live run
Use a separate test org and build holder or verify exclusive use and a reliable teardown path first. Admission checks for another user's hub, so sleeping a fixture is not cleanup. Do not change any existing machine. Record isolation, sleep/wake, and return separately from coordinator placement. A C34 keyless hub cannot place coordinators.

## Initial check
At main `a2866ab87`, #1044 was open. Production readiness returned 200 and anonymous hub lookup returned 401. This worker lacked production Vercel and boxd access. No fixture was created.
