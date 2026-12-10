---
name: Land aura-api gateway readiness fix and verify live
overview: Bring ENG172's uncommitted readiness fix into a fresh branch of my own, check and ship it through the merge queue, keep the default gateway as is because router.aura.ai does not resolve, then run the live checks against aura-api on Vercel and report what only the user can fix.
created_at: 2026-12-10T00:08:14Z
author: f42f081b34137d283fb85a41364ee10eea37451dd4661f2fe222eb04019730af
machine: local
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: completed
- id: apply
  content: Apply ENG172's diff and changelog (renamed to my branch) into my checkout
  status: completed
- id: readme
  content: Note in the aura-api README that router.aura.ai does not resolve and Render needs the 10.9 redeploy
  status: completed
- id: check
  content: Run fmt, clippy, tests and the file size check in repos/aura-api
  status: completed
- id: ship
  content: 'Ship: held. COO2 redirected to zauth.aura.ai verification, which drops the gateway readiness change, and zauth.aura.ai doesn''t resolve, so the brief says stop and report'
  status: cancelled
- id: live
  content: Live checks run against api.aura.ai on the current deploy (no new deploy)
  status: completed
- id: report
  content: Report results and the user-only dashboard actions to COO2
  status: completed
---

# Land aura-api gateway readiness fix and verify live

Bring ENG172's uncommitted readiness fix into a fresh branch of my own, check and ship it through the merge queue, keep the default gateway as is because router.aura.ai does not resolve, then run the live checks against aura-api on Vercel and report what only the user can fix.

## Todos

- [x] Start a fresh task branch with git_start_task
- [x] Apply ENG172's diff and changelog (renamed to my branch) into my checkout
- [x] Note in the aura-api README that router.aura.ai does not resolve and Render needs the 10.9 redeploy
- [x] Run fmt, clippy, tests and the file size check in repos/aura-api
- [-] Ship: held. COO2 redirected to zauth.aura.ai verification, which drops the gateway readiness change, and zauth.aura.ai doesn't resolve, so the brief says stop and report
- [x] Live checks run against api.aura.ai on the current deploy (no new deploy)
- [x] Report results and the user-only dashboard actions to COO2

<!-- end of generated header: edit below -->

## What I found while planning

ENG172's folder (`.../worktrees/2ed70ca7...`) sits on the same commit as my checkout (`1a6fb563`) and holds four changes under `repos/aura-api`: `src/auth/gateway.rs` (the `ping` now asks `GET /v1/auth/me` without a token: 401 or 403 is ready, 404 or anything else is unavailable), a new test `ready_reports_a_gateway_without_the_sign_in_route` in `tests/it/health.rs`, two README edits, and a changelog file. The diff is small and correct as read; `StatusCode` is already imported in `gateway.rs`.

The gateway question has no good answer today. I probed every candidate:

| Gateway | What it answers |
|---|---|
| `https://router.aura.ai` | Does not resolve. Google DNS returns NXDOMAIN from the aura.ai Cloudflare zone; there is no record for it. |
| `https://aura-router.onrender.com` | `/health` 200, `/v1/auth/me` 404: the old build. Render keeps the original onrender subdomain when a service is renamed, so this is most likely the renamed aura-gateway service, never redeployed from the monorepo. |
| `https://aura-gateway.onrender.com` | 503 "This service has been suspended by its owner". |
| `https://gateway.aura.ai` | Cloudflare 525 (SSL handshake to the origin fails) on every path. |
| `https://aura-harness-aura-gateway.vercel.app` | 500 `FUNCTION_INVOCATION_FAILED` on every path. |
| `https://api.aura.ai` | This is aura-api itself on Vercel, not a gateway. |

So no gateway serves `/v1/auth/me`. Per the brief, I will not change aura-api's default gateway (it stays `https://aura-router.onrender.com`, the service the user has to redeploy) and will not build a gateway. Live aura-api today answers `/health/ready` with `"gateway": "ok"`, which is exactly the lie the readiness fix removes.

## Landing the readiness fix

I start a fresh branch with `git_start_task` ("aura-api gateway readiness"), then apply ENG172's tracked changes with `git diff` from its folder piped into `git apply --3way` in my checkout, and copy its changelog text into `repos/aura-api/changelog.d/aura-api-gateway-readiness-rus813.md` (named after my branch). ENG172's folder is only read, never written.

I add one sentence to the README's gateway note: `https://router.aura.ai` does not resolve, and `aura-router.onrender.com` is the service to redeploy following `docs/monorepo.md` section 10.9 (Root Directory `repos/aura-gateway`). The default in `config/mod.rs` stays as is.

Checks, run from `repos/aura-api`: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `bash repos/aura-harness/scripts/check_file_size.sh` from the repo root. Then `git_ship`, and fix on the same branch if the queue rejects it.

## Live checks after the deploy

Once the merge lands and Vercel redeploys main, I check against `https://aura-harness-aura-api.vercel.app`:

- `GET /health` should be 200 and `GET /health/ready` should now be 503 with `"gateway": "unavailable"`, which proves the fix is live.
- `POST /v1/sign-in`, `GET /v1/me` and an image upload, with a throwaway bearer token and a tiny generated PNG, are expected to answer 503 `AUTH_UNAVAILABLE`. Because the gateway refuses every request, no user, org or blob is created, so there is nothing to clean up; I will confirm that from the responses.

If a working gateway turns up before then (for example the user redeploys Render), I rerun the checks with a real token and delete any test upload and user I create.

## What goes back to COO2

The report lists each check with its status and body, and the dashboard actions only the user can take: redeploy the Render service behind `aura-router.onrender.com` from `repos/aura-gateway` per section 10.9 (or unsuspend `aura-gateway.onrender.com`), fix or remove the broken Vercel gateway project, add a `router.aura.ai` DNS record if that name is wanted, and, if a different gateway URL is chosen, set `AURA_GATEWAY_URL` in the "aura prod" Vercel project and redeploy.
