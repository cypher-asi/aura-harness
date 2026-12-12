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
- A zpay API key (credit checks go to zpay at `https://zpay.zero.tech`)
- Anthropic API key (and optionally OpenAI/xAI)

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

| Variable | Required | Description |
|---|---|---|
| `PORT` | No | Server port (default: 3000, Render uses 10000) |
| `AUTH0_DOMAIN` | Yes | Auth0 domain for JWKS |
| `AUTH0_AUDIENCE` | Yes | Auth0 audience identifier |
| `AUTH_COOKIE_SECRET` | Yes | Shared secret for HS256 token validation (same as aura-network) |
| `AURA_API_ORIGIN` | No | aura-api's origin, whose `/.well-known/jwks.json` signs gateway tokens (default: `https://api.aura.ai`) |
| `INTERNAL_SERVICE_TOKEN` | Yes | Token for service-to-service auth |
| `ANTHROPIC_API_KEY` | Yes | Platform Anthropic API key |
| `OPENAI_API_KEY` | No | Platform OpenAI API key (required for GPT models) |
| `XAI_API_KEY` | No | Platform xAI API key (required for Grok models and xAI Remote MCP tools) |
| `MOONSHOT_API_KEY` | No | Platform Moonshot API key (required for Kimi K3) |
| `ZPAY_URL` | No | zpay, the billing service (default: `https://zpay.zero.tech`) |
| `ZPAY_API_KEY` | Yes | zpay's service API key (zpay's own `ZPAY_API_KEY`) |
| `AURA_NETWORK_URL` | No | aura-network URL for usage recording |
| `AURA_NETWORK_TOKEN` | No | aura-network internal service token |
| `AURA_STORAGE_URL` | No | aura-storage URL for message storage |
| `AURA_STORAGE_TOKEN` | No | aura-storage internal service token |
| `CORS_ORIGINS` | No | Comma-separated allowed origins. Omit for permissive (dev mode) |
| `RATE_LIMIT_RPM` | No | Max requests per minute per user (default: 60) |
| `TRUSTED_PROXY_HOPS` | No | Reverse proxies in front of the gateway that append to `X-Forwarded-For`, counting the one that connects to it (default: 0). See [Client IP](#client-ip) |

### Client IP

The public-guest rate limit is per client IP. By default that is the
socket peer address and `X-Forwarded-For` is ignored, since any client
can send one. Behind reverse proxies, set `TRUSTED_PROXY_HOPS` to how
many of them append to `X-Forwarded-For`: the client is then the entry
that many places from the right, and anything left of it is ignored.

On Render (`*.onrender.com`) a request passes Cloudflare, Render's load
balancer and the proxy that connects to the service, and the header
arrives as `<client-sent entries>, <client>, <Cloudflare>, <load
balancer>`, so set `TRUSTED_PROXY_HOPS=3`. Without it every guest shares
the proxy's address and one limit. A custom domain or another proxy in
front changes the count: check the header the service receives first.

---

## Authentication

All proxy endpoints require a JWT in the `Authorization: Bearer <token>` header. Tokens are obtained by logging in via zOS API (`POST https://zosapi.zero.tech/api/v2/accounts/login`).

Both RS256 (Auth0 JWKS) and HS256 (shared secret) tokens are accepted — same token format as aura-network and aura-storage. So are aura-api's EdDSA gateway tokens (`aud` `aura-gateway`, `sub` the user billed), which a cloud hub's members use instead of a zID token; see [docs/api.md](docs/api.md#authentication).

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
