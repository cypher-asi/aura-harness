---
name: Retire aura-router; aura-gateway on Vercel at gateway.aura.ai
overview: Remove every reference to the old aura-router (repo, Render service, env names and labels) and make repos/aura-gateway deploy as the Vercel project "aura-gateway", served at https://gateway.aura.ai, the new default gateway URL.
created_at: 2026-12-12T18:05:52Z
author: 60b6f1ff8f3aeffb5d9b0456a6db62ca77f91d0c0fb2a955ed619bfbcf2d54ae
model: claude/claude-opus-5-5
machine: aura-rus881-60b6
todos:
- id: gw-lib
  content: 'Gateway server: lib + app builder + background spawner + S3 creds + watermark'
  status: pending
- id: gw-vercel
  content: aura-gateway-vercel crate, api file, vercel.json, README deploy section
  status: pending
- id: harness-refs
  content: 'Harness: default URL gateway.aura.ai, drop AURA_ROUTER_* aliases, rename labels/docs/tests'
  status: pending
- id: zbilling-refs
  content: z-billing + gateway service name aura-gateway, docs
  status: pending
- id: docs
  content: monorepo.md 10.9, root README, CODEOWNERS, workflows, plans, changelogs
  status: pending
- id: ship
  content: fmt/clippy/test all touched workspaces, ship, verify live
  status: pending
---

# Retire aura-router; aura-gateway on Vercel at gateway.aura.ai

Remove every reference to the old aura-router (repo, Render service, env names and labels) and make repos/aura-gateway deploy as the Vercel project "aura-gateway", served at https://gateway.aura.ai, the new default gateway URL.

## Todos

- [ ] Gateway server: lib + app builder + background spawner + S3 creds + watermark
- [ ] aura-gateway-vercel crate, api file, vercel.json, README deploy section
- [ ] Harness: default URL gateway.aura.ai, drop AURA_ROUTER_* aliases, rename labels/docs/tests
- [ ] z-billing + gateway service name aura-gateway, docs
- [ ] monorepo.md 10.9, root README, CODEOWNERS, workflows, plans, changelogs
- [ ] fmt/clippy/test all touched workspaces, ship, verify live

<!-- end of generated header: edit below -->

## Gateway on Vercel

The gateway follows aura-api's pattern: Vercel's Rust runtime, one function, every path rewritten to it, and deploys from Vercel's Git integration on push to main. No GitHub secrets are needed.

- `crates/server` gets a `lib.rs`. A new `app` module builds the router from the environment, with errors in place of `expect`. `main.rs` becomes a thin binary on top of it.
- A new `background` module replaces the handlers' `tokio::spawn`. Billing, usage recording and storage writes run after the response, so on Vercel they are registered with the runtime's `wait_until` through a task-local spawner. That way the instance is not frozen before they finish. On the plain server they are still `tokio::spawn`.
- A new crate `crates/vercel` (`aura-gateway-vercel`) and `api/aura-gateway-vercel.rs` hold the bridge. It streams the response body (SSE), keeps the invocation alive until the body ends, and sets the client IP from Vercel's `x-real-ip`, so the guest rate limit still works per client.
- `vercel.json` sets maxDuration 800 (Pro) and an `ignoreCommand`, so pushes that don't touch the gateway are not rebuilt. It also adds `.vercelignore` and `public/robots.txt`.
- S3: Vercel reserves `AWS_*` and sets its own values for them, so the gateway reads `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` and `S3_REGION` first.
- The watermark is compiled in as the default, since the function bundle has no `assets/`.

## References removed

- Harness: the default gateway URL becomes `https://gateway.aura.ai`. The `AURA_ROUTER_URL` and `AURA_ROUTER_JWT` aliases are dropped, and labels and docs say aura-gateway. The changes are text and constants only.
- Gateway and z-billing: the service name sent to z-billing becomes `aura-gateway`, as does z-billing's cost-telemetry gate. `PRICING_SOURCE` and the test fixtures are renamed too.
- Docs: monorepo.md 10.9 is rewritten for Vercel and records the project name `aura-gateway`. The top README, CODEOWNERS, workflows, `.env.example` files and `.aura/plans` are updated.
- CHANGELOG.md files are not edited (repo rule). Unreleased changelog.d entries are corrected where they are now wrong.

## Decisions

- Vercel project name: `aura-gateway` (user's correction).
- maxDuration is 800 s, which needs Vercel Pro. On Hobby, set it to 300.
- Request bodies over 4.5 MB can't reach a Vercel Function. This is reported, with a recommendation, not worked around here.
