<h1 align="center">aura-gateway</h1>

<p align="center">
  <b>LLM proxy and billing router for the AURA platform.</b>
</p>

## Overview

aura-gateway is the LLM proxy layer for AURA. All LLM requests from clients (desktop, web, mobile) route through this service. It authenticates users, checks credit balance, forwards requests to the LLM provider with the platform API key, and records usage for billing and stats.

The platform API key never reaches the client — it lives only on the server.

---

## Quick Start

### Prerequisites

- Rust toolchain
- For billing, the gateway's zauth service credential: credit checks
  and debits go to zpay at `https://zpay.zero.tech` with the gateway's
  own zauth token (see
  [Billing with the gateway's zauth token](#billing-with-the-gateways-zauth-token)).
  Without it the gateway runs, and paid requests answer
  `503 BILLING_UNAVAILABLE`
- Nothing else is required: the gateway starts with no environment at
  all. Provider keys (Anthropic, OpenAI, xAI, ...) are optional; a model
  whose provider has no key answers `400` "<provider> provider not
  configured"

### Setup

```
cp .env.example .env
# Edit .env with your API keys and service URLs

cargo run
```

The server starts on `http://0.0.0.0:3000` by default.

### Health Check

```
curl http://localhost:3000/health
```

### Environment Variables

No variable is required. Sign-in is zauth (zID) and aura-api tokens,
checked against their published keys, so the gateway holds no auth
secret for them. zpay is called with the gateway's own zauth service
token, from the `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID` and
`ZAUTH_MACHINE_KEY` credential; without it paid requests answer
`503 BILLING_UNAVAILABLE`. Auth0
(`AUTH0_DOMAIN`, `AUTH0_AUDIENCE`), the cookie secret
(`AUTH_COOKIE_SECRET`) and `INTERNAL_SERVICE_TOKEN` are deprecated and
no longer read: delete them from a deployment.

| Variable | Required | Description |
|---|---|---|
| `PORT` | No | Server port (default: 3000). The server only; Vercel ignores it |
| `AURA_API_ORIGIN` | No | aura-api's origin, whose `/.well-known/jwks.json` signs gateway tokens (default: `https://api.aura.ai`) |
| `ZAUTH_URL` | No | zauth's origin, whose `/.well-known/jwks.json` signs zID access tokens and where the gateway signs in for zpay (default: `https://zauth.zero.tech`) |
| `ZAUTH_ISSUER` | No | The `iss` a zauth token must carry (default: `https://zauth.zero.tech`, the `JWT_ISSUER` live zauth tokens carry) |
| `ZAUTH_AUDIENCE` | No | An audience a user's zauth token's `aud` must name (default: `zero-vault`). Not zpay's audience: never set it to `zpay` |
| `ZAUTH_IDENTITY_ID` | For billing | The gateway's zauth service identity, which zpay lets in (production: `c6f4fde9-84f5-43c0-8080-d3ea50806d9c`). From the credential file of `scripts/setup-aura-gateway-token.sh` |
| `ZAUTH_MACHINE_ID` | For billing | The machine enrolled for that identity. From the credential file |
| `ZAUTH_MACHINE_KEY` | For billing | **Secret.** The machine key seed, 64 hex digits, from the credential file. Never logged; a malformed one stops startup without being repeated |
| `ZAUTH_MACHINE_KEY_EPOCH` | No | The machine key's epoch (default: 0) |
| `ANTHROPIC_API_KEY` | No | Platform Anthropic API key (required for Claude models) |
| `OPENAI_API_KEY` | No | Platform OpenAI API key (required for GPT models) |
| `XAI_API_KEY` | No | Platform xAI API key (required for Grok models and xAI Remote MCP tools) |
| `MOONSHOT_API_KEY` | No | Platform Moonshot API key (required for Kimi K3) |
| `ZPAY_URL` | No | zpay, the billing service (default: `https://zpay.zero.tech`). There is no zpay key: zpay is called with the gateway's zauth token |
| `AURA_NETWORK_URL` | No | aura-network URL for usage recording |
| `AURA_NETWORK_TOKEN` | No | aura-network internal service token |
| `AURA_STORAGE_URL` | No | aura-storage URL for message storage |
| `AURA_STORAGE_TOKEN` | No | aura-storage internal service token |
| `CORS_ORIGINS` | No | Comma-separated allowed origins. Omit for permissive (dev mode) |
| `RATE_LIMIT_RPM` | No | Max requests per minute per user (default: 60) |
| `S3_BUCKET_NAME` | No | Bucket for generated images; unset, images aren't uploaded |
| `S3_REGION` | No | The bucket's region, read before `AWS_REGION` (default: `us-east-1`) |
| `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` | No | The bucket's credentials, read before the AWS default chain. Required on Vercel, which reserves the `AWS_*` names |
| `WATERMARK_PATH` | No | PNG laid over generated images (default: the built-in `assets/watermark.png`) |
| `TRUSTED_PROXY_HOPS` | No | Reverse proxies in front of the gateway that append to `X-Forwarded-For`, counting the one that connects to it (default: 0). See [Client IP](#client-ip) |

### Client IP

The public-guest rate limit is per client IP. By default that is the
socket peer address and `X-Forwarded-For` is ignored, since any client
can send one. Behind reverse proxies, set `TRUSTED_PROXY_HOPS` to how
many of them append to `X-Forwarded-For`: the client is then the entry
that many places from the right, and anything left of it is ignored.

Behind a proxy that appends to `X-Forwarded-For`, count it in
`TRUSTED_PROXY_HOPS`; without it every guest shares the proxy's address
and one limit. Check the header the service receives first.

On Vercel, leave `TRUSTED_PROXY_HOPS` unset: the function's bridge
(`crates/vercel`) takes the client's address from `x-real-ip`, which
Vercel's edge sets, and hands it to the gateway as the socket peer.

---

## Deploying on Vercel

The gateway is served at **https://gateway.aura.ai** by the Vercel
project **aura-gateway**, as one Vercel Function on Vercel's Rust runtime
(beta, on Fluid compute), the way aura-api is. `vercel.json` rewrites
every path to `api/aura-gateway-vercel.rs`, which serves every route with
the same router as the server binary (`crates/server/src/app/`). Vercel
builds it from source with `cargo build --release --bin
aura-gateway-vercel`, with the toolchain the repo's `rust-toolchain.toml`
pins.

| File | What |
|---|---|
| `crates/vercel` | The bridge to Vercel's Rust runtime (`vercel_runtime`): streams each answer, keeps the invocation open until it and the billing it started are done, and takes the client's address from `x-real-ip`. |
| `api/aura-gateway-vercel.rs` | The Vercel Function itself: where Vercel looks for it. |
| `vercel.json` | Every path rewritten to that function; at most 800 s per request; a push that changes nothing here (or the toolchain) isn't built. |
| `public/` | The only static files Vercel serves (a `robots.txt`), so the sources are never published. |

### Set up the project

1. **New project** from `cypher-asi/aura-harness`, named `aura-gateway`.
2. **Settings, Build and Deployment:** Root Directory `repos/aura-gateway`;
   "Include files outside the root directory in the Build Step" on (the
   top's `rust-toolchain.toml`); Framework Preset Other, with the Build,
   Output and Install commands left at their defaults.
3. **Settings, Git:** production branch `main`. Each push to `main` that
   changes `repos/aura-gateway/` deploys it.
4. **Settings, Functions:** Fluid compute on (the default; the Rust
   runtime needs it). `maxDuration` 800 s needs the Pro plan; on Hobby
   lower it to 300 in `vercel.json`.
5. **Environment variables**, for Production and Preview: none is
   required; the gateway starts and `/health` answers without any. Add
   the provider keys for the models it should serve (a provider without
   one answers "not configured"), and from the table above whatever else
   the old service had, except `PORT`, `TRUSTED_PROXY_HOPS`, the `AWS_*`
   ones and the deprecated `AUTH0_*`, `AUTH_COOKIE_SECRET` and
   `INTERNAL_SERVICE_TOKEN`. The bucket's AWS keys go in
   as `S3_ACCESS_KEY_ID` and `S3_SECRET_ACCESS_KEY`, and its region as
   `S3_REGION`: Vercel reserves the `AWS_*` names and sets its own.
   Billing is zpay, reached with the gateway's own zauth token: set
   `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID` and `ZAUTH_MACHINE_KEY`
   (sensitive) from the credential file (see
   [Billing with the gateway's zauth token](#billing-with-the-gateways-zauth-token)).
   Set no zpay key (a left-over `ZPAY_API_KEY` is ignored with a
   warning; delete it), `ZPAY_URL` only for another deployment, and
   `ZAUTH_URL`, `ZAUTH_ISSUER` and `ZAUTH_AUDIENCE` only for another
   zauth.
6. **Settings, Domains:** add `gateway.aura.ai`.
7. **Check:** `curl https://gateway.aura.ai/health` answers 200 with
   `"status":"ok"`; then one model call through the harness, whose
   default gateway is this address.

### Build pitfalls (seen 2026-12-12)

- **`"framework": null` in `vercel.json`.** Without it the project's
  framework preset applies and every deploy failed in about 4 s, before
  building. `null` is "Other", as aura-api's project is set.
- **No `.cargo/config.toml`.** Vercel's Rust builder (`@vercel/rust`)
  reads it after compiling and fails with "Cannot read properties of
  undefined (reading 'target')" when it has no `[build]` table. The
  workspace's `resolver = "3"` does what that file did.
- **Check a change locally** with the Vercel CLI from the repo's top
  (linked with Root Directory `repos/aura-gateway`), `cargo-zigbuild` and
  `zig` on the `PATH`: `vercel build` must end "Build Completed".

### Limits on Vercel

- **Request bodies:** at most 4.5 MB; Vercel refuses a bigger one (413
  `FUNCTION_PAYLOAD_TOO_LARGE`) before the gateway runs. A long
  conversation with several images can pass that.
- **Time:** 800 s per request on Pro (300 s on Hobby). A streamed answer
  still running then is cut off.
- **Per-instance memory:** the per-user and guest rate limits and the
  key caches live in each instance, so with several instances the limits
  are looser.

### Running it as Vercel does, locally

```
cargo build --bin aura-gateway-vercel
VERCEL_DEV=1 VERCEL_DEV_PORT=3000 ANTHROPIC_API_KEY=... ./target/debug/aura-gateway-vercel
```

---

## Authentication

All proxy endpoints require a JWT in the `Authorization: Bearer <token>` header. The harness sends its zID access token: a sign-in through zauth (`https://zauth.zero.tech`), EdDSA, `iss` `https://zauth.zero.tech`, `aud` `zero-vault`, `sub` the zID identity billed.

aura-api's EdDSA gateway tokens are accepted too (`aud` `aura-gateway`, `sub` the user billed), which a cloud hub's members use instead of a zID token; see [docs/api.md](docs/api.md#authentication). Nothing else is: Auth0 RS256 tokens and self-signed HS256 tokens (the old cookie secret) are refused, and there is no `X-Internal-Token` service sign-in.

### Decisions: no auth secrets, nothing required (COO2, for the user)

- Auth0 sign-in, the cookie secret (self-signed HS256 tokens) and
  `INTERNAL_SERVICE_TOKEN` are removed from the gateway entirely: code,
  config and docs. zauth is the access mechanism; aura-api's gateway
  tokens stay for a cloud hub's members.
- No environment variable is required to start. Provider keys are
  optional: a model whose provider has no key answers `400` "<provider>
  provider not configured", before any credit check, never a crash.
- `ZPAY_API_KEY` stays ignored, with its warning.
- The gateway uses no database.
- `AURA_NETWORK_TOKEN`, `AURA_STORAGE_TOKEN` and the `S3_*` credentials
  remain, optional: they are service credentials for the optional usage
  stats, message storage and image uploads, kept until the user decides
  their fate.

### Billing with the gateway's zauth token

zpay's usage endpoints let in one service: a zauth access token for the
audience `zpay` whose subject is the gateway's own zauth identity
(`c6f4fde9-84f5-43c0-8080-d3ea50806d9c`, registered in zauth's
`SERVICE_CLIENTS`). The credit check (`POST /v1/usage/check`) and the
debits (`POST /v1/usage`) carry that token as `Authorization: Bearer`,
never the user's token and no `X-API-Key` or `X-Service-Name`. The
`user_id` in each body, the signed-in user's id, names whose account is
checked or debited.

zauth has no OAuth `client_credentials` grant for services: its machine
keys are zid ML-DSA-87 keys. The gateway signs in with its machine key
instead (`crates/domain/proxy/src/zauth/`):

1. `GET {ZAUTH_URL}/v1/auth/challenge?machine_id=…` returns a challenge.
2. The gateway signs it with the machine key derived from
   `ZAUTH_MACHINE_KEY`, `ZAUTH_IDENTITY_ID` and `ZAUTH_MACHINE_ID`.
3. `POST {ZAUTH_URL}/v1/auth/login/machine` with `audience: "zpay"`
   returns a token of at most 15 minutes and a refresh token.

One token is kept in memory per instance and renewed about 60 s before
it expires (`POST /v1/auth/refresh`, a new sign-in if that fails). A
token with 30 s or less left is never sent. zpay answering `401` drops
the token, and the call is retried once with a new one. A second `401`,
a `403` (zpay doesn't allow this identity), a `503`, zauth refusing or
unreachable, or no credential set is `503 BILLING_UNAVAILABLE`: the
credit check fails closed, and a failed debit is logged with its
`event_id`.

**Getting the credential.** `scripts/setup-aura-gateway-token.sh`
checks (or, the first time, creates) the gateway's zauth identity. It
keeps the secret in `~/aura-gateway.credential` (three lines:
`ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY`), asks zauth
for a `zpay` token and asks zpay whether it lets the gateway in, then
prints the Vercel commands for the three settings. Production's identity
exists already. Run the script on the trusted machine that holds that
identity's credential file; without that file, the script would create
a new identity, which zauth and zpay don't know yet. Never set the
zauth script's `ZAUTH_AUDIENCE=zpay` here: in the gateway,
`ZAUTH_AUDIENCE` is the audience of users' tokens.

---

## API Reference

See [docs/api.md](docs/api.md) for the full API reference.

---

## Architecture

```
Client (aura-code / mobile / web)
    |
    | JWT + Anthropic-format request
    v
aura-gateway
    |
    |-- 1. Validate JWT
    |-- 2. Check credits (zpay)
    |-- 3. [Enrichment hook - future]
    |-- 4. Forward to provider (Anthropic / OpenAI / xAI / Moonshot)
    |-- 5. Stream response back to client
    |-- 6. Debit credits (zpay)
    |-- 7. Record usage (aura-network)
    |-- 8. Store messages (aura-storage)
    |
    v
LLM Provider (api.anthropic.com / api.openai.com / api.x.ai / api.moonshot.ai)
```

Grok requests with tools, `xai_tools`, `server_tools`, or `xai_mcp_servers`
route through xAI's OpenAI-compatible Responses API so Remote MCP and
server-side xAI tools can run upstream.
Grok model routing uses Aura's platform `XAI_API_KEY`; user X account access
belongs behind explicit MCP server/tool integrations.
Aura prompt-cache keys are forwarded to xAI Chat Completions as
`x-grok-conv-id` and to xAI Responses as `prompt_cache_key`.
Grok 4.7 is available as `aura-grok-4-7`, `grok-4.7`, or `xai/grok-4.7`,
with a 500K context window and native low/medium/high/xhigh reasoning.
GPT-6 Astra, Sol, and Luna are available through their `aura-gpt-6-*`
aliases with 1.05M context windows, 30-minute prompt caching, and native
reasoning-effort controls. Claude Opus 5.5 is available as
`aura-claude-opus-5-5` with a 1M context window and adaptive thinking.
Kimi K3 routes directly to Moonshot's OpenAI-compatible Chat Completions API
using Aura's platform `MOONSHOT_API_KEY`; stable cache keys are forwarded as
`prompt_cache_key`.

---

## License

MIT
