---
name: 'Render Network R1: token sign-in and integration'
overview: 'Add a `render-network` built-in integration, modelled on Runpod. The user can paste a scoped Render access token in INTEGRATIONS > Render Network > Connect…, and it is sealed in the existing `secrets.sealed`. Every Render call goes through one documented seam (`RenderApi`). Because Render publishes no endpoint reference, the shipped backend is "unpublished": it never guesses. The tools, limits, spend ledger and watchdog are built in full and tested against a fake backend.'
created_at: 2026-12-02T07:22:36Z
author: ce3ef56b0442cc0958e8c7da640edbc129ff3932f53ac8b6b5444e8ebe03cd04
model: claude/claude-opus-5-5
machine: aura-rus231-ce3e
todos:
- id: branch
  content: Update the task branch to the latest main and check whether RUS227's design doc has landed
  status: pending
- id: seam
  content: Add render_network token, error, api and unpublished modules in aura-exec-tools
  status: pending
- id: limits
  content: Add SpendLimits, estimate and SpendLedger with clock and spend lock
  status: pending
- id: tools
  content: 'Add RenderOp/RenderTool: read, cancel and spend tools with watchdog and bounded output'
  status: pending
- id: exec-tests
  content: 'Unit tests with FakeRender: limits table, ledger, watchdog, unpublished, no token leak'
  status: pending
- id: adapter
  content: Add RenderNetwork adapter, manifest, health, caller in IntegrationContext, BuiltinOptions dir
  status: pending
- id: app
  content: Wire the ledger dir in aura-app and update app, registry and it tests
  status: pending
- id: docs
  content: Add the integrations.md entry, the doc status line if present, and the changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, crate tests and the file-size check, then git_ship
  status: pending
---

# Render Network R1: token sign-in and integration

Add a `render-network` built-in integration, modelled on Runpod. The user can paste a scoped Render access token in INTEGRATIONS > Render Network > Connect…, and it is sealed in the existing `secrets.sealed`. Every Render call goes through one documented seam (`RenderApi`). Because Render publishes no endpoint reference, the shipped backend is "unpublished": it never guesses. The tools, limits, spend ledger and watchdog are built in full and tested against a fake backend.

## Todos

- [ ] Update the task branch to the latest main and check whether RUS227's design doc has landed
- [ ] Add render_network token, error, api and unpublished modules in aura-exec-tools
- [ ] Add SpendLimits, estimate and SpendLedger with clock and spend lock
- [ ] Add RenderOp/RenderTool: read, cancel and spend tools with watchdog and bounded output
- [ ] Unit tests with FakeRender: limits table, ledger, watchdog, unpublished, no token leak
- [ ] Add RenderNetwork adapter, manifest, health, caller in IntegrationContext, BuiltinOptions dir
- [ ] Wire the ledger dir in aura-app and update app, registry and it tests
- [ ] Add the integrations.md entry, the doc status line if present, and the changelog.d entry
- [ ] Run fmt, clippy -D warnings, crate tests and the file-size check, then git_ship

<!-- end of generated header: edit below -->

## What R1 is, and what Render lets us build

Phase R1 in `repos/aura-harness/docs/render-network-and-vault.md` (RUS227's branch `aura/render-network-vault-design-rus227`, queued as q713) is the control plane: the client, the manifest, Test, the Read, Spends and `cancel_job` tools, the limits and the spend ledger, tested against a fake Render. Transfers (R2), skills and assisted mode (R3), the vault (V1-V4) and cloud agents (C1, C2, R4) stay out.

I re-read Render's docs on know.rendernetwork.com today: `api-access.md`, `access-keys.md`, `cost-calculator.md` and `render-tiers.md`. They still publish no base URL, endpoints, request or response shapes, error codes or tier rates. They do document:

- Tokens, with scopes Scenes, Jobs, Frames and Frame Outputs.
- The tiers with their GPU and VRAM choices: Economy allows 1 to 4 GPUs and 3, 6, 8 or 11 GB of VRAM. Priority allows 1 to 8 GPUs (Redshift 1 to 4) and 3 to 32 GB.
- The estimate formula: OB score × time per frame × frames × the tier's rate.

So R1 builds everything the doc asks for behind one trait, `RenderApi`, the single place the reference will plug in. The shipped backend, `UnpublishedApi`, supports no calls, so it sends nothing to Render and invents no endpoints. The tools, limits, ledger and watchdog are complete and tested end to end against an in-memory `FakeRender` that implements the same trait. With no wire format to copy, a fake HTTP server would have to guess one; that is the one change from the doc's "fake Render server".

A consequence worth stating: **with the shipped backend, R1 submits nothing billable.** `create_job` and `approve_frames` exist, are guarded and tested, but are not offered to agents until a backend supports them.

## Sign-in: pasting the token

The INTEGRATIONS panel is generic (it lists `Registry::views()`), so adding the integration to `builtin()` puts a Render Network row with Connect… (masked input, Ctrl+V), Settings, Test and Disconnect into the terminal and desktop with no UI code. The token is sealed by the existing `SealedSecrets` in `<data_dir>/integrations/secrets.sealed`, next to Runpod's key.

The manifest, in `aura-engine-integrations/src/builtin/render_network.rs`:

- The id is `render-network` and the name is "Render Network". Tools are named `render_network_<tool>`.
- Sign-in is `AuthKind::ApiKey` labelled "Access token". The env variable is `RENDER_NETWORK_TOKEN`. The hint reads: create one at render.x.io > Access Tokens with Scenes, Jobs, Frames and Frame Outputs, never All; needs API access.
- Cloud delivery is `CloudDelivery::Never`. No username or password is ever asked for.

**Test and Connect.** `Registry::connect` stores a key only after `health` passes.

- While the backend supports the account call, health calls it. It reports the account id and balance, with the email masked as Runpod masks it.
- Under `UnpublishedApi`, health only checks the token's shape (`AccessToken::new`): trimmed, not empty, no whitespace or control characters, at most 4 KiB. It passes with the summary "token accepted, not checked with Render: its API reference isn't published yet". This deliberately weakens "a passing check proves the key works" for Render, and the module docs and the changelog say so.
- No report or error ever contains any part of the token.

## The seam and the tools, in `aura-exec-tools/src/render_network/`

The folder is a module directory from the start, with each file under 500 lines:

- `token.rs`: `AccessToken`, redacted in `Debug` and `Display` (`AccessToken(***)`), with a crate-private `expose`. It mirrors `runpod::ApiKey`.
- `api.rs`: the `RenderApi` async trait, `ApiCall` (the list of calls) and `supports(ApiCall)`.
  - Each method takes the `&AccessToken`: `account`, `list_scenes`, `list_jobs`, `job`, `estimate`, `create_job`, `approve_frames` and `cancel_job`.
  - It holds the domain types, limited to what the docs describe: `Account`, `Scene`, `JobSummary`, `Job`, `JobRequest`, `Tier`, `Renderer`, `Frames` and `FrameSelection`. `JobRequest` holds the scene, target, a frame range, an optional resolution, tier, GPUs, VRAM and auto-approve.
- `unpublished.rs`: `UnpublishedApi`. Every call is `RenderError::NotPublished { call }`, and the error points to Phase 0.
- `error.rs`: `RenderError` (thiserror). Its variants are NotPublished, InvalidArgs, Limit, Unauthorized, NotFound, Api, Timeout, Unreachable, BadResponse and Ledger. No variant carries the token.
- `limits.rs`: `SpendLimits` with the doc's defaults (25 credits a job, 100 a month, 250 frames, `economy` only, 2 GPUs, 11 GB of VRAM, no OB score, auto-approve off). It adds `economy_rate` and `priority_rate` (credits per OB-hour, unset), since Render documents no rates.
  - It provides `from_lookup` and `validate`, as Runpod's does.
  - Its checks cover frames, an allowed tier, GPUs and VRAM against both the limit and the tier's documented choices, the per-job cap, the month cap and the balance.
- `estimate.rs`: Render's estimate when the backend supports one. Otherwise the local formula, which needs `seconds_per_frame`, an OB score and the tier's rate. If any is missing the estimate is unknown, and **an unknown estimate is refused** for spending.
- `ledger.rs`: `SpendLedger`, a JSON file with one row per job: job id, agent, estimate, reported cost and month (`YYYY-MM`, UTC).
  - The month's total counts the larger of the estimate and the reported cost.
  - It is written atomically (temp file plus rename) off the async threads.
  - A ledger file that can't be read refuses spending instead of starting over, since starting over would forget the month's spend.
  - A `tokio::sync::Mutex` is held from the checks through `create_job`, so two agents can't both pass the month cap.
  - The month comes from an injected `Clock` (`system_clock()` in the app, a fixed one in tests).
- `tools/`: `RenderOp` and `RenderTool`, with `mod.rs`, `args.rs`, `read.rs`, `spend.rs` and `schemas.rs`.
  - The tools are `account`, `list_scenes`, `list_jobs`, `job_status` and `estimate` (Read), `cancel_job` (Write, never limited), and `create_job` and `approve_frames` (Spends).
  - `create_job` checks its arguments, then the limits, the estimate, the month and the balance (an unknown balance is refused). Only then does it call the API, and it records the job in the ledger.
  - `approve_frames` refuses a job that isn't in this hub's ledger, which means one not created through aura. Approve those in Render's web app.
  - `job_status` and `list_jobs` store a reported cost. A job past 1.5 × `max_credits_per_job` is cancelled (the watchdog), and the result says so.
  - Results are capped at 32 KiB, reusing `runpod::bounded`.
- `mod.rs` holds the module docs (boundaries, invariants), the re-exports and `RENDER_NETWORK_TOKEN_ENV`.

## The adapter and the small shared change

`aura-engine-integrations/src/builtin/render_network.rs` contains:

- `RenderNetwork::new(ledger_path)`, which uses `UnpublishedApi`.
- `RenderNetwork::with_api(api, ledger, clock)`, the seam a real HTTP client plugs into once Render sends the reference.
- The manifest **offers only the tools the backend can back**: just `estimate` under `UnpublishedApi`, as the doc says ("drops any tool it can't back").
- Config fields with defaults, with `allowed_tiers` as a choice of `economy`, `priority` or `economy,priority`. Status is Misconfigured when a limit doesn't parse.
- Effects map to `ToolEffect`. Each tool times out after 30 s.

`BuiltinOptions` gains `dir: Option<PathBuf>`. `aura-app/src/integrations/mod.rs` passes `<data_dir>/integrations`, and the ledger lives at `render-network-ledger.json` there. Without a dir, the ledger is kept in memory.

`IntegrationContext` gains `with_caller(agent)` and `caller()`, set by `Registry::call`, so ledger rows name the agent. This is the only change to shared integration code.

## Tests

Unit tests sit in `aura-exec-tools/src/render_network/tests/` (`support.rs` with `FakeRender`, plus `read.rs`, `spend.rs`, `ledger.rs` and `unpublished.rs`), as Runpod's do:

- Spending refusals are table-driven: too many frames, a tier not allowed, too many GPUs, a VRAM value that isn't a choice for the tier, an unknown estimate, the per-job cap, the month cap from the ledger, the balance, and an unknown balance. Each one asserts the fake saw **no** `create_job`.
- The success path records the ledger row with the agent.
- The ledger round-trips through its file, and an unreadable ledger refuses spending.
- The watchdog cancels a job past 1.5 × the per-job cap.
- `approve_frames` refuses a job missing from the ledger.
- Every call to `UnpublishedApi` is NotPublished.
- No tool output or error contains the token, and the token's `Debug` is redacted.

`builtin/render_network/tests.rs` covers the adapter:

- The manifest's id, auth and env.
- Under `UnpublishedApi` only `estimate` is offered.
- Connect through a `Registry` stores the token, and the report holds no part of it.
- Connect refuses a token with whitespace and stores nothing.
- A tool runs through `Registry::call` with a fake backend, and the ledger names the caller.
- A bad limit gives Misconfigured.

In `tests/it/builtin.rs`, the listed ids include `render-network`. A new test connects Render with `SealedSecrets` in a tempdir and checks that the file doesn't hold the token in plain text. In `aura-app/src/integrations/tests.rs`, the expected id list is updated, and the panel's Render row takes an "Access token".

## Docs, changelog, checks

- `docs/integrations.md` gets a short Render Network entry: how to connect, and that the job tools wait on Render's reference. The full section stays with R3.
- If RUS227's doc is on main by then, its status line notes that R1 is built (behind the unpublished backend). If not, it is left alone to avoid a conflict.
- A changelog entry goes in `repos/aura-harness/changelog.d/render-r1-token-sign-in-and-integration-rus231.md`.
- No new dependencies: chrono is already in `aura-exec-tools`. So hakari needs no change, but `cargo hakari generate` is run to confirm.
- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-exec-tools render_network`, `cargo test -p aura-engine-integrations`, `cargo test -p aura-app integrations`, and `bash scripts/check_file_size.sh`. Then `git_ship`.

## What the report will list as missing from Render's docs

- The base URL and every endpoint: account and balance, scenes, jobs, a single job, create, approve, cancel and estimate.
- The request and response shapes, the auth header form, error codes and rate limits.
- The scopes each call needs.
- Whether a cost or estimate can be read.
- The tier rates and their unit.
- When credits are charged.
- Upload and download mechanics, which belong to R2.
