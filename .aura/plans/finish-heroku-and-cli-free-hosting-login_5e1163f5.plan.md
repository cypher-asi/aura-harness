---
name: Finish Heroku and CLI-free hosting login
overview: Recover the draft, check its authentication and hosting behavior against the providers’ published contracts, and ship the verified changes through the merge queue.
created_at: 2026-12-07T03:05:29Z
author: ceae40a800d77264cc48bc4e6195308995b1889e24f5c7393047e66242e4c181
model: chatgpt/gpt-6.2-astra
machine: aura-rus633-ceae
todos:
- id: verify
  content: Recover the hosting draft and verify each provider contract against official documentation.
  status: pending
  phase: Contract review
- id: finish
  content: Finish Heroku registration and the supported CLI-free connection paths.
  status: pending
  phase: Implementation
- id: cover
  content: Add provider fixtures and connection regression tests; update setup docs and changelog.
  status: pending
  phase: Verification
- id: ship
  content: Run formatting, crate tests and Clippy, then submit to the merge queue.
  status: pending
  phase: Release
---

# Finish Heroku and CLI-free hosting login

Recover the draft, check its authentication and hosting behavior against the providers’ published contracts, and ship the verified changes through the merge queue.

## Todos

- [ ] Recover the hosting draft and verify each provider contract against official documentation.
- [ ] Finish Heroku registration and the supported CLI-free connection paths.
- [ ] Add provider fixtures and connection regression tests; update setup docs and changelog.
- [ ] Run formatting, crate tests and Clippy, then submit to the merge queue.

<!-- end of generated header: edit below -->

## Reconcile the draft with current hosting support
The checked-out `repos/aura-harness/crates/engine/aura-engine-integrations/src/builtin/hosting/mod.rs` registers Render and Vercel, not Heroku. Locate the draft in branch history or checkpoints and compare its diff with the current target before porting it. Preserve unrelated work and keep hosting credentials on the hub.

## Check the provider contracts
Compare each draft login flow with the provider’s official documentation, including credential type, authorization headers, endpoints, required parameters, and response shapes. For Heroku, check Platform API version negotiation and the distinction between an app, a build and a release. Keep a reference to the relevant documentation in `repos/aura-harness/docs/integrations.md`. Where browser-issued tokens are supported, use the existing Connect form and secret store rather than requiring a CLI or collecting the user's account password. Do not invent a device or OAuth flow a provider has not documented.

## Prove the flow without a live deployment
Finish the provider module and its registration in `src/builtin/mod.rs` within the integrations crate. Exercise the CLI-free connection from credential entry through validation and subsequent authenticated use. Use local HTTP fixtures to assert provider request and response contracts, refusal of invalid credentials, target identity checks before writes, and absence of secrets in errors. Do not deploy to a real app as a test.

## Release checks
Update the hosting setup instructions and branch-named changelog fragment. From `repos/aura-harness`, run formatting checks, tests for the integrations crate and other affected crates, and Clippy on changed targets with warnings denied. Submit with `git_ship` and distinguish queue submission from a confirmed merge in the report.
