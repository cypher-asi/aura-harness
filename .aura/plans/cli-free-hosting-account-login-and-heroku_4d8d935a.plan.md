---
name: CLI-free hosting account login and Heroku
overview: Connect Heroku, Render Hosting and Vercel from the terminal UI and have their existing integration registry consume the verified credential. Keep sessions ephemeral unless the operator explicitly chooses the secure vault.
created_at: 2026-12-07T00:48:00Z
author: bee062ba4db583a5dfb9550f2baf02681305a747d58a8b93189a449ddcdc0f7d
model: chatgpt/gpt-6.2-astra
machine: aura-rus631-bee0
todos:
- id: contracts
  content: Verify provider grant, API, scope and registration contracts from official documentation.
  status: pending
  phase: Design
- id: sessions
  content: Implement identity-scoped session resolution and explicit vault persistence.
  status: pending
  phase: Build
- id: heroku
  content: Register Heroku and implement guarded hosting tools with API mocks.
  status: pending
  phase: Build
- id: login
  content: Connect masked and registered login flows to slash commands and logout.
  status: pending
  phase: Build
- id: ship
  content: Verify credential lifecycle, secrecy and integration use; document and ship.
  status: pending
  phase: Verify
---

# CLI-free hosting account login and Heroku

Connect Heroku, Render Hosting and Vercel from the terminal UI and have their existing integration registry consume the verified credential. Keep sessions ephemeral unless the operator explicitly chooses the secure vault.

## Todos

- [ ] Verify provider grant, API, scope and registration contracts from official documentation.
- [ ] Implement identity-scoped session resolution and explicit vault persistence.
- [ ] Register Heroku and implement guarded hosting tools with API mocks.
- [ ] Connect masked and registered login flows to slash commands and logout.
- [ ] Verify credential lifecycle, secrecy and integration use; document and ship.

<!-- end of generated header: edit below -->

## Credential path
`builtin/hosting/mod.rs` already defines registry-backed, hub-executed hosting tools. `aura-app/src/integrations/secrets.rs` currently chooses the vault, a sealed file or memory automatically; that choice is not consent to persist a login. Add a session credential path at registry resolution, scoped to the signed-in identity, provider and intended account/team. Validate with a read-only provider request before replacing anything. Preserve vault policy and agent access checks; never let a cloud agent inherit a different identity’s session. Fail closed on expiry and stale identity rather than falling through to an unrelated environment key. Explicit save must require an available persistent vault.

## Provider contracts
Verify and cite the Heroku Dev Center OAuth and Platform API references, Render API authentication documentation and Vercel authorization and REST API references. Record which grants issue expiring credentials accepted by the actual hosting endpoints, what scopes they need and which require registering an app. Do not equate an identity token with API authorization or borrow a provider CLI’s client ID. Implement supported registered flows with state and documented callback protections, cancellation, bounded timeouts and provider expiry. Offer masked provider-token entry without an Aura app registration. Describe exactly what disconnect removes locally and where users can revoke provider access.

## Commands and integration
Extend `aura-ui-terminal/src/app/slash/account.rs` and the slash parser for both spellings, preserving current zOS and plan commands. Keep credentials and OAuth exchanges out of normal input submission, diagnostics and history, including rejected inline arguments. Route completion to the running app’s integration registry; map Render to `render-hosting`, not another Render service, and verify Vercel team scope. Add Heroku in `aura-engine-integrations/src/builtin/hosting/` and register it in `builtin/mod.rs`. Use the documented Platform API for app discovery and release history and only expose writes whose target and source can be validated. Never exercise writes on a real provider.

## Evidence and delivery
Use local HTTP mocks and deterministic clocks to test successful login through an actual tool call, identity switches, provider refusal versus local expiry, logout, cancellation, vault opt-in and unavailable vault. Check error and UI output with sentinel secrets and preserve existing login tests. Document registration, setup-free paths and limitations. Format, lint, run affected suites, add a changelog entry and submit to the merge queue.
