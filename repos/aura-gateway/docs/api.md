# aura-gateway API Reference

LLM proxy service for the Aura platform. Authenticates users, enforces rate limits and credit billing, then forwards requests to the appropriate LLM provider using platform-managed API keys.

Base URL: `https://gateway.aura.ai/` (the Vercel project `aura-gateway`)

---

## Authentication

All authenticated endpoints require a JWT in the `Authorization` header:

```
Authorization: Bearer <token>
```

These tokens are accepted:

| Algorithm | Source |
|-----------|--------|
| EdDSA | zauth access tokens (a zID sign-in, what the harness sends), checked against `<ZAUTH_URL>/.well-known/jwks.json` |
| EdDSA | aura-api's gateway tokens, checked against `<AURA_API_ORIGIN>/.well-known/jwks.json` |

No other token is: Auth0 RS256 tokens and self-signed HS256 tokens (the
old `AUTH_COOKIE_SECRET`) are refused with `401 UNAUTHORIZED`. The
gateway holds no auth secret and has no service-to-service sign-in
(`INTERNAL_SERVICE_TOKEN` is gone).

An EdDSA token whose `iss` is zauth's issuer is checked as a zauth
token, any other as an aura-api token; each check verifies the issuer
itself. A zauth token is taken only with `iss` `ZAUTH_ISSUER`
(`https://zauth.zero.tech`), an `aud` naming `ZAUTH_AUDIENCE`
(`zero-vault`), an unexpired `exp`, an `nbf` (when present) that has
passed and a non-empty `sub`, the zID identity billed. The gateway does
not introspect it. The user's token is not what bills: credit checks
and debits go to zpay with the gateway's own zauth service token, naming
the user in the body (see [zpay](#zpay)).

An aura-api gateway token is what a cloud hub's member machines call
with instead of a zID token (`POST /v1/hub/gateway-token` on aura-api).
It is taken only with `iss` aura-api's origin (`https://api.aura.ai`),
`aud` `aura-gateway`, an unexpired `exp` and a non-empty `sub`, the user
billed. aura-api's key set is cached for five minutes and fetched again
when a token names a key id it doesn't hold (at most every ten seconds).

---

## Endpoints

### GET /health

Health check. No authentication required.

**Response** `200 OK`

```json
{
  "status": "ok",
  "timestamp": "2026-03-24T12:00:00.000Z"
}
```

---

### GET /v1/auth/me

Who the caller's sign-in belongs to. aura-api (`repos/aura-api`) checks
its callers' zOS sign-ins here, so it holds no JWT secrets of its own.
The token is checked like every other authenticated route; nothing
upstream is called and no extra rate limit applies.

**Authentication:** JWT (required)

**Response** `200 OK`, with `Cache-Control: no-store`

```json
{
  "user_id": "string"
}
```

The body is the user ID alone: no claims, no token. A missing or invalid
token is `401 UNAUTHORIZED` (see [Error Responses](#error-responses)).

---

### POST /v1/messages

Anthropic-compatible LLM proxy. Authenticates the caller, verifies credit balance, forwards the request to the resolved LLM provider, returns the response, and records usage in the background.

**Authentication:** JWT (required)

**Content-Type:** `application/json`

**Body size limit:** 25 MB (supports image content blocks)

#### Request Body

Follows the [Anthropic Messages API](https://docs.anthropic.com/en/api/messages) format. All fields not listed below are passed through to the provider untouched.

##### Required Fields

| Field | Type | Description |
|-------|------|-------------|
| `model` | string | Model identifier. Determines which provider receives the request (see [Provider Routing](#provider-routing)). |
| `messages` | array | Conversation history. Each element is an object with `role` (`"user"` or `"assistant"`) and `content`. |

##### Optional Fields

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `stream` | boolean | `false` | Enable Server-Sent Events streaming. |
| `max_tokens` | integer | — | Maximum number of tokens to generate. |
| `temperature` | float | — | Sampling temperature. |
| `system` | string | — | System prompt prepended to the conversation. |

Any additional Anthropic-compatible fields (e.g. `top_p`, `top_k`, `stop_sequences`, `metadata`, `tools`, `tool_choice`) are forwarded as-is.

##### Optional Headers

These headers attach the request to an Aura session for event recording in aura-storage. All are optional; if omitted, the request is still proxied but no session events are stored.

| Header | Type | Description |
|--------|------|-------------|
| `X-Aura-Session-Id` | UUID | Session identifier |
| `X-Aura-Agent-Id` | UUID | Project agent identifier |
| `X-Aura-Project-Id` | UUID | Project identifier |
| `X-Aura-Org-Id` | UUID | Organization identifier (optional even when other session headers are present) |

#### Provider Routing

The `model` field determines which upstream provider handles the request.

| Model prefix | Provider | Upstream endpoint |
|-------------|----------|-------------------|
| `claude-*` | Anthropic | `https://api.anthropic.com/v1/messages` |
| `gpt-*`, `o1-*`, `o3-*`, `o4-*`, `codex-*` | OpenAI | `https://api.openai.com/v1/chat/completions` |
| `grok-*`, `aura-grok-*`, `xai/grok-*` | xAI | `https://api.x.ai/v1/chat/completions` or `https://api.x.ai/v1/responses` when tools are present |
| `kimi-k3`, `aura-kimi-k3`, `moonshot/kimi-k3` | Moonshot | `https://api.moonshot.ai/v1/chat/completions` |

Unsupported model prefixes return `400 Bad Request`.

OpenAI routing requires the `OPENAI_API_KEY` environment variable to be configured; if it is absent, requests for OpenAI models return `400 Bad Request`.
xAI routing requires Aura's platform `XAI_API_KEY` environment variable to be configured; if it is absent, requests for Grok models return `400 Bad Request`. Caller-supplied provider-key headers are ignored for xAI model routing; X account access should be exposed through configured MCP tools instead.
Kimi K3 routing requires Aura's platform `MOONSHOT_API_KEY`; if it is absent,
K3 requests return `400 Bad Request`. The router forwards
`X-Aura-Prompt-Cache-Key` as Moonshot's `prompt_cache_key`.

When a caller supplies `X-Aura-Prompt-Cache-Key`, the router forwards it to
xAI Chat Completions as `x-grok-conv-id`; tool-bearing xAI Responses requests
receive the same value as `prompt_cache_key`.

#### xAI Tools and Remote MCP

Grok requests that include any non-empty `tools`, `xai_tools`, `server_tools`, or `xai_mcp_servers` array are routed through xAI's OpenAI-compatible Responses API. Anthropic-style `tools` are translated into Responses function tools. xAI-native server-side tool objects are passed through from `xai_tools` or `server_tools`.

Remote MCP servers can be supplied with `xai_mcp_servers`:

```json
{
  "model": "aura-grok-4-5",
  "max_tokens": 512,
  "messages": [
    { "role": "user", "content": [{ "type": "text", "text": "Search the docs" }] }
  ],
  "xai_mcp_servers": [
    {
      "server_url": "https://mcp.deepwiki.com/mcp",
      "server_label": "deepwiki",
      "server_description": "Documentation search",
      "allowed_tools": ["ask_question"]
    }
  ]
}
```

`server_url` and `server_label` are required. `server_description`, `allowed_tools`, `authorization`, and `headers` are forwarded when provided.

#### Non-Streaming Response

When `stream` is `false` (or omitted), the provider's full JSON response is returned as-is.

**Response headers:**

```
Content-Type: application/json
X-Context-Usage: 0.4532
X-Model-Max-Tokens: 200000
```

| Header | Description |
|--------|-------------|
| `X-Context-Usage` | Float (0-1) representing how much of the model's context window has been consumed. Calculated from `input_tokens / max_context_tokens`. |
| `X-Model-Max-Tokens` | Maximum context window size for the model (in tokens). |

#### Streaming Response

When `stream` is `true`, the provider's SSE stream is forwarded to the client with context usage appended.

**Response headers:**

```
Content-Type: text/event-stream
Cache-Control: no-cache
X-Accel-Buffering: no
X-Model-Max-Tokens: 200000
```

Each event follows the standard SSE format (`data: {...}\n\n`). The final provider event is `data: [DONE]`.

After the provider stream ends, the router appends a custom `x_context_usage` event:

```
event: x_context_usage
data: {"contextUsage":0.4532,"inputTokens":90640,"outputTokens":1500,"maxTokens":200000}
```

| Field | Description |
|-------|-------------|
| `contextUsage` | Float (0-1) representing context window consumption. |
| `inputTokens` | Total input tokens for this request. |
| `outputTokens` | Total output tokens generated. |
| `maxTokens` | Maximum context window for the model. |

#### Request Flow

```
Client                    aura-gateway              zpay              Provider        Background
  |                            |                       |                 |                |
  |-- POST /v1/messages ------>|                       |                 |                |
  |                            |-- 1. Validate JWT     |                 |                |
  |                            |-- 2. Rate limit check |                 |                |
  |                            |-- 3. Parse model      |                 |                |
  |                            |-- 4. Resolve provider |                 |                |
  |                            |-- 5. Pre-check ------>|                 |                |
  |                            |   (min 1 credit)      |                 |                |
  |                            |<-- credits ok --------|                 |                |
  |                            |-- 6. Forward request ------------------>|                |
  |<-- 7. Return response -----|<------------------------------------- --|                |
  |                            |-- 8. Debit actual cost --------------->zpay              |
  |                            |-- 9. Record usage ------------------->aura-network       |
  |                            |-- 10. Store events ------------------>aura-storage       |
```

1. **Validate JWT** — Verify the bearer token (see [Authentication](#authentication)). Reject with `401` on failure.
2. **Rate limit check** — Enforce per-user sliding window. Reject with `429` if exceeded.
3. **Parse request** — Extract `model` and `stream` from the request body. Reject with `400` if the body is invalid or `model` is missing.
4. **Resolve provider** — Map the model prefix to a provider. Reject with `400` if the model is unsupported or the provider is not configured.
5. **Pre-check credits** — Call zpay to confirm the user has at least 1 credit. Reject with `402` if insufficient, `503` if zpay is unreachable, refuses the gateway's service token or the gateway has no zauth credential.
6. **Forward to provider** — Send the request to the upstream provider using the platform API key. Return `502` if the provider is unreachable.
7. **Return response** — Stream or return the provider response to the client.
8. **Debit credits** _(background)_ — Post actual token usage cost to zpay. Fire-and-forget.
9. **Record usage** _(background)_ — Post usage stats to aura-network. Fire-and-forget.
10. **Store events** _(background)_ — If session headers were present, post conversation events to aura-storage. Fire-and-forget.

#### Rate Limiting

Requests are rate-limited per user using a sliding window algorithm.

| Parameter | Value |
|-----------|-------|
| Window | 1 minute (sliding) |
| Default limit | 60 requests per minute |
| Configurable via | `RATE_LIMIT_RPM` environment variable |

When the limit is exceeded, the response includes a `Retry-After` header indicating how many seconds the client should wait before retrying.

#### Error Responses

All errors follow a consistent format:

```json
{
  "error": {
    "code": "ERROR_CODE",
    "message": "Human-readable description"
  }
}
```

##### Error Codes

| HTTP Status | Code | Description |
|-------------|------|-------------|
| 400 | `BAD_REQUEST` | Invalid JSON, missing `model` field, unsupported model prefix, or OpenAI provider not configured |
| 401 | `UNAUTHORIZED` | Missing or invalid JWT |
| 402 | `INSUFFICIENT_CREDITS` | User does not have enough credits. Balance and required amount included in the message string. |
| 429 | `RATE_LIMITED` | Per-user rate limit exceeded. Response includes `Retry-After` header. |
| 502 | `PROVIDER_ERROR` | Upstream LLM provider is unreachable or returned an unexpected error |
| 503 | `BILLING_UNAVAILABLE` | zpay is unreachable or failing, refused the gateway's service token (`401` twice, `403`), or the gateway has no zauth sign-in (zauth down or refusing, or `ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`, `ZAUTH_MACHINE_KEY` unset) |

##### 402 Example

```json
{
  "error": {
    "code": "INSUFFICIENT_CREDITS",
    "message": "Insufficient credits: balance=0, required=1"
  }
}
```

##### 429 Example

```
HTTP/1.1 429 Too Many Requests
Retry-After: 12
Content-Type: application/json

{
  "error": {
    "code": "RATE_LIMITED",
    "message": "Too many requests. Retry after 12 seconds."
  }
}
```

---

## Cross-Service Integration

aura-gateway communicates with three backend services. The pre-check call is synchronous and blocks the request; all other calls are fire-and-forget in the background after the client receives its response.

### zpay

Credit checks and debits carry the gateway's own zauth service token
as `Authorization: Bearer`: a token for the audience `zpay` issued to
the gateway's service identity, which zpay lets call its usage
endpoints for any user. The gateway gets it by signing in to zauth
with its machine key (`ZAUTH_IDENTITY_ID`, `ZAUTH_MACHINE_ID`,
`ZAUTH_MACHINE_KEY`), keeps it in memory and renews it about 60 s
before it expires; see the README, "Billing with the gateway's zauth
token". It holds no zpay key and sends no `X-API-Key` or
`X-Service-Name`. The check and debit bodies name `user_id`, the
signed-in user's id, as whose account zpay checks or debits. Each check
or debit has 10 s. zpay answering `401` gets one retry with a new
token; a debit that still fails is logged with the usage `event_id`.

The user's own billing routes are different: they read the user's own
account (`/me`), so they forward the caller's own token.

| Operation | Method | Endpoint | Timing |
|-----------|--------|----------|--------|
| Credit pre-check | POST | `/v1/usage/check` | Synchronous, with the gateway's service token (blocks the request if insufficient) |
| Debit actual cost | POST | `/v1/usage` | Background (fire-and-forget), with the gateway's service token |
| A user's own billing | GET | `/v1/accounts/me`, `/v1/subscriptions/me`, `/v1/credits/transactions`, `/v1/payments` | Synchronous, with the caller's JWT (see [Billing](#billing)) |
| A user's subscription changed | POST | `/v1/subscriptions/checkout`, `/v1/subscriptions/portal`, `/api/subscriptions/cancel` | Synchronous, with the caller's JWT (see [Billing](#billing)) |

### aura-network

| Operation | Method | Endpoint | Timing |
|-----------|--------|----------|--------|
| Record usage stats | POST | `/internal/usage` | Background (fire-and-forget). Sends `orgId`, `projectId`, `zeroUserId`, `durationMs`. |

### aura-storage

| Operation | Method | Endpoint | Timing |
|-----------|--------|----------|--------|
| Store conversation events | POST | `/internal/events` | Background (fire-and-forget) |

---

## Billing

A signed-in user's own billing, read from zpay. The Aura Profile
app's Billing section reads it here (`repos/aura-harness/docs/billing.md`).

Each route requires a valid JWT (`Authorization: Bearer <token>`, `401`
without one). The gateway then forwards **the caller's own token** to
the matching zpay user endpoint and passes zpay's status and
JSON body back unchanged, so zpay decides what the user may read;
the gateway has no key of its own for zpay. zpay gets 10 s to
answer; unreachable or slower is `503 BILLING_UNAVAILABLE`.

| Route | zpay endpoint | Answer |
|-------|--------------------|--------|
| `GET /v1/billing/account` | `GET /v1/accounts/me` | Balance and lifetime purchased, granted and used credits, plan, auto-refill. Creates the billing account on first read. |
| `GET /v1/billing/subscription` | `GET /v1/subscriptions/me` | Plan, `is_subscribed`, `status`, monthly credits and price, current period start and end. |
| `GET /v1/billing/transactions?limit&offset` | `GET /v1/credits/transactions` | Credit history, newest first, with `has_more`. |
| `GET /v1/billing/payments?limit` | `GET /v1/payments` | Stripe payments, with `has_more`. `503` when Stripe is not configured, `404` when the user has no Stripe customer. |

Only `limit` (at most 100) and `offset` (at most 100,000; transactions
only) are forwarded, as numbers; a value that is not a number is `400`,
and any other query parameter is dropped.

### Changing the subscription

Three `POST` routes change the caller's subscription the same way: the
JWT is checked, the caller's own token is forwarded and zpay's
status and body come back unchanged. None of them charges money:
checkout and the portal answer a Stripe URL the user opens and confirms
in, and cancelling ends the subscription with its period.

| Route | Body | zpay endpoint | Answer |
|-------|------|--------------------|--------|
| `POST /v1/billing/subscription/checkout` | `{"plan": "pro" \| "crusader" \| "sage"}` | `POST /v1/subscriptions/checkout` | `{"url"}`: a Stripe Checkout session for the plan. zpay's `400` when the user already has a subscription. |
| `POST /v1/billing/subscription/portal` | none | `POST /v1/subscriptions/portal` | `{"url"}`: the Stripe Customer Portal, to change plans or the card. `400` without a Stripe customer. |
| `POST /v1/billing/subscription/cancel` | none | `POST /api/subscriptions/cancel` | `{"cancelled": true}`: the subscription ends with its period. `400` without one. |

Checkout's body is built by the gateway from the plan alone: any other
plan is `400 BAD_REQUEST` without a call to zpay, and any other
field is dropped. The status a cancel sets shows in `GET
/v1/billing/subscription` once Stripe's webhook has reached zpay,
usually within seconds.

---

## Image Generation

Two paths available:
- **Non-streaming** (`POST /v1/generate-image`) — Synchronous. Client sends request, waits, gets final S3 URLs back in one response. No polling needed. Best for API/programmatic use.
- **Streaming** (`POST /v1/generate-image/stream`) — SSE. Client connects once and receives real-time events (progress, partial image previews, completion). No polling needed. Best for UI with live feedback.

Both paths auto-store artifacts in aura-storage when `projectId` is provided.

### POST /v1/generate-image

Synchronous image generation. Client waits for the full response — no polling or WebSocket needed.

**Authentication:** JWT (required)

**Request body:**

```json
{
  "prompt": "string (required)",
  "size": "1024x1024 | 1536x1024 | 1024x1536 | 256x256 | 512x512 | auto (default: 1024x1024)",
  "model": "gpt-image-1 | dall-e-3 | dall-e-2 | gemini-nano-banana (default: gpt-image-1)",
  "images": ["url or base64 data URL"] (optional, reference images),
  "promptMode": "new | remix | edit (optional — overrides model selection: new/remix → gpt-image-1, edit → gemini)",
  "isIteration": "boolean (default: false — when true, style lock prompt is not appended)",
  "projectId": "uuid (optional — if provided, artifact is auto-stored in aura-storage)",
  "parentId": "uuid (optional — parent artifact for iteration tracking)",
  "name": "string (optional — artifact name)"
}
```

**Response:** `200 OK`

```json
{
  "success": true,
  "imageUrl": "https://aura-images.s3...watermarked.png",
  "originalUrl": "https://aura-images.s3...original.png",
  "meta": {
    "model": "gpt-image-1",
    "size": "1024x1024",
    "prompt": "original prompt",
    "provider": "openai",
    "created": 1711234567
  }
}
```

A style lock prompt is automatically appended to generation requests for consistent product render output, unless `isIteration` is `true`.

**Billing:** Flat per-generation cost (26 credits/$0.26 for GPT-Image-1, 20/$0.20 for DALL-E 3, 7/$0.07 for DALL-E 2, 13/$0.13 for Gemini).

---

### POST /v1/generate-image/stream

Same as above but returns SSE stream with progress and partial image events.

**Authentication:** JWT (required)

**Request body:** Same as `POST /v1/generate-image`

**Response:** SSE stream (`text/event-stream`)

Events:

```
data: {"type":"start","ts":"2026-03-26T10:00:00Z"}

data: {"type":"progress","percent":10,"message":"Generating image..."}

data: {"type":"partial-image","data":"data:image/png;base64,..."}

data: {"type":"progress","percent":50,"message":"Refining..."}

data: {"type":"completed","imageUrl":"https://...","originalUrl":"https://...","meta":{...}}
```

Error event:
```
data: {"type":"error","code":"GENERATION_FAILED","message":"..."}
```

---

### GET /v1/generate-image/config

Returns available image generation models and estimated generation times.

**Authentication:** JWT (required)

**Response:** `200 OK`

```json
{
  "defaultModel": "gpt-image-1",
  "models": [
    {
      "id": "gpt-image-1",
      "name": "GPT Image 1",
      "provider": "openai",
      "etaMs": 20000,
      "supportsReferences": true
    },
    {
      "id": "dall-e-3",
      "name": "DALL-E 3",
      "provider": "openai",
      "etaMs": 15000,
      "supportsReferences": false
    },
    {
      "id": "gemini-nano-banana",
      "name": "Gemini Flash Image",
      "provider": "google",
      "etaMs": 25000,
      "supportsReferences": true
    }
  ]
}
```

---

## 3D Generation (Tripo)

3D generation takes 45-120 seconds, so it's always asynchronous. Two paths available:
- **Non-streaming** (`POST /v1/generate-3d`) — Returns a `taskId` immediately. Client polls `GET /v1/generate-3d/:taskId` for status until complete. Best for API/programmatic use where SSE isn't practical.
- **Streaming** (`POST /v1/generate-3d/stream`) — SSE. Server handles the full lifecycle (submit → poll → complete). Client connects once and receives events — no polling needed. Best for UI with live feedback.

Both paths auto-store artifacts in aura-storage when `projectId` is provided.

### POST /v1/generate-3d

Submit an image-to-3D generation task. Returns a task ID immediately. Client polls `GET /v1/generate-3d/:taskId` for status.

**Authentication:** JWT (required)

**Request body:**

```json
{
  "imageUrl": "string (required — publicly accessible URL or base64 data URL)",
  "prompt": "string (optional)",
  "projectId": "uuid (optional — if provided, artifact is auto-stored in aura-storage on completion)",
  "parentId": "uuid (optional — parent artifact for iteration tracking)",
  "name": "string (optional — artifact name)"
}
```

If `imageUrl` is a base64 data URL, it is automatically uploaded to S3 first (Tripo requires a URL).

**Response:** `200 OK`

```json
{
  "success": true,
  "taskId": "string",
  "etaMs": 45000
}
```

**Billing:** 50 credits ($0.50) per generation, charged on task submission.

---

### POST /v1/generate-3d/stream

Submit and stream 3D generation progress via SSE. The server handles the full lifecycle — submit, poll, store artifact, and push events to the client.

**Authentication:** JWT (required)

**Request body:** Same as `POST /v1/generate-3d`

**Response:** SSE stream (`text/event-stream`)

Events:

```
data: {"type":"start","ts":"2026-03-27T10:00:00Z"}

data: {"type":"submitted","taskId":"uuid"}

data: {"type":"progress","percent":10,"message":"Generating 3D model..."}

data: {"type":"completed","taskId":"uuid","glbUrl":"https://...","polyCount":12345}
```

Error event:
```
data: {"type":"error","code":"GENERATION_FAILED","message":"..."}
```

If `projectId` is provided, the artifact is automatically stored on completion.

---

### GET /v1/generate-3d/:taskId

Check the status of a 3D generation task.

**Authentication:** JWT (required)

**Path params:** `taskId` (string)

**Response:** `200 OK`

```json
{
  "status": "processing | success | failed | queued",
  "taskId": "string",
  "glbUrl": "string | null (GLB model URL when complete)",
  "polyCount": "integer | null",
  "error": "string | null (error message if failed)"
}
```

No additional charge on status check.

---

## Environment Variables

No variable is required: the gateway starts with an empty environment.
A model whose provider key is unset answers `400 BAD_REQUEST`
"<provider> provider not configured", before any credit check. Without
the three `ZAUTH_*` credential settings, paid requests answer
`503 BILLING_UNAVAILABLE`; only some of them, or a malformed one, stops
startup with the setting named. The
deprecated `AUTH0_DOMAIN`, `AUTH0_AUDIENCE`, `AUTH_COOKIE_SECRET` and
`INTERNAL_SERVICE_TOKEN` are no longer read, and `ZPAY_API_KEY` is
ignored with a warning.

| Variable | Required | Default | Description |
|----------|----------|---------|-------------|
| `PORT` | No | `3000` | Server listen port (the server only; not on Vercel) |
| `AURA_API_ORIGIN` | No | `https://api.aura.ai` | aura-api, whose key set signs gateway tokens |
| `ZAUTH_URL` | No | `https://zauth.zero.tech` | zauth, whose key set signs zID access tokens and where the gateway signs in for zpay |
| `ZAUTH_ISSUER` | No | `https://zauth.zero.tech` | The `iss` a zauth token must carry |
| `ZAUTH_AUDIENCE` | No | `zero-vault` | An audience a user's zauth token's `aud` must name. Not zpay's audience: never `zpay` |
| `ZAUTH_IDENTITY_ID` | For billing | — | The gateway's zauth service identity (production `c6f4fde9-84f5-43c0-8080-d3ea50806d9c`) |
| `ZAUTH_MACHINE_ID` | For billing | — | Its enrolled machine |
| `ZAUTH_MACHINE_KEY` | For billing | — | **Secret.** The machine key seed, 64 hex digits. Never logged |
| `ZAUTH_MACHINE_KEY_EPOCH` | No | `0` | The machine key's epoch |
| `ANTHROPIC_API_KEY` | No | — | Platform Anthropic API key (required for `claude-*` requests) |
| `OPENAI_API_KEY` | No | — | Platform OpenAI API key (required for `gpt-*`/`o1-*`/`o3-*`/`o4-*`/`codex-*` models) |
| `XAI_API_KEY` | No | — | Platform xAI API key (required for `grok-*`, `aura-grok-*`, and xAI Remote MCP tool requests) |
| `MOONSHOT_API_KEY` | No | — | Platform Moonshot API key (required for `kimi-k3` and `aura-kimi-k3`) |
| `ZPAY_URL` | No | `https://zpay.zero.tech` | zpay, the billing service, base URL. No zpay key: checks and debits carry the gateway's zauth token |
| `AURA_NETWORK_URL` | No | — | aura-network base URL for usage recording |
| `AURA_NETWORK_TOKEN` | No | — | Internal service token for aura-network |
| `AURA_STORAGE_URL` | No | — | aura-storage base URL for event recording |
| `AURA_STORAGE_TOKEN` | No | — | Internal service token for aura-storage |
| `GOOGLE_API_KEY` | No | — | Google API key (required for Gemini image generation) |
| `TRIPO_API_KEY` | No | — | Tripo API key (required for 3D generation) |
| `S3_BUCKET_NAME` | No | — | S3 bucket for image uploads (required for image generation) |
| `S3_REGION` | No | `AWS_REGION`, else `us-east-1` | The bucket's region |
| `S3_ACCESS_KEY_ID`, `S3_SECRET_ACCESS_KEY` | No | the AWS default chain | The bucket's credentials. Required on Vercel, which reserves the `AWS_*` names |
| `AWS_REGION`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` | No | — | Read by the AWS default chain when the `S3_*` ones are unset (a server of its own) |
| `WATERMARK_PATH` | No | built in (`assets/watermark.png`) | Path to watermark image file |
| `CORS_ORIGINS` | No | — | Comma-separated list of allowed CORS origins |
| `RATE_LIMIT_RPM` | No | `60` | Maximum requests per minute per user |
