---
name: Guard explicit push URLs before transport selection
overview: Git documents that an explicit push URL is exempt from pushInsteadOf. Keep the existing rewrites and add a push-specific configuration check independent of URL selection.
created_at: 2026-12-08T01:36:24Z
author: cd88edf9f4c35b93ed0099e32f19878e79a5c49d612e9db61848a63fbae46ab3
model: chatgpt/gpt-6.2-astra
machine: aura-rus707-cd88
todos:
- id: guard
  content: Add the push-specific guard.
  status: pending
- id: verify
  content: Test the guarded configuration offline.
  status: pending
- id: ship
  content: Document and ship the verified change.
  status: pending
---

# Guard explicit push URLs before transport selection

Git documents that an explicit push URL is exempt from pushInsteadOf. Keep the existing rewrites and add a push-specific configuration check independent of URL selection.

## Todos

- [ ] Add the push-specific guard.
- [ ] Test the guarded configuration offline.
- [ ] Document and ship the verified change.

<!-- end of generated header: edit below -->

## Guard and verification
Set an intentionally invalid value for the boolean `push.followTags` in the inherited Git configuration. Git's built-in push reads this boolean during startup; ordinary URL resolution does not. Leave shell refusal untouched. Use an isolated offline fixture with explicit push URLs to verify Git sees and rejects the guarded boolean while ordinary remote inspection still works. Do not exercise a push or contact a remote.
