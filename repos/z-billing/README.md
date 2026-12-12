<h1 align="center">z-billing</h1>

<p align="center">
  <b>Credit-based billing system for the AURA platform.</b>
</p>

## Overview

z-billing is the billing service for AURA. It handles credit accounts, usage-based billing, and payment processing. Users purchase Z Credits which are spent on LLM inference, compute resources, and API calls. aura-gateway calls z-billing to check balances and debit credits on every LLM request.

---

## Quick Start

### Prerequisites

- Rust 1.91+
- PostgreSQL 15+

### Setup

```
cp .env.example .env
# Edit .env with your database URL and auth config

cargo run --release -p z-billing-service
```

The server starts on `http://0.0.0.0:8080` by default.

### In the monorepo

This is `repos/z-billing` in the Aura monorepo, a Cargo workspace of
its own: run `cargo` from this folder. Plain commands check everything;
there are no features to turn on:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test
```

The tests run the real router on an in-memory store (`MemoryStore`) and
sign users in with real HS256 tokens. The Postgres store has its own
tests, which run against a real database when one is named:

```
docker compose -f dev-postgres/compose.yaml up -d
Z_BILLING_TEST_DATABASE_URL=postgres://zbilling:zbilling@127.0.0.1:5433/zbilling \
    cargo test -p z-billing-store --test it
```

They read `Z_BILLING_TEST_DATABASE_URL`, else `AURA_DB_TEST_URL` (the
merge queue's throwaway Postgres), and never `DATABASE_URL`. Each test
migrates a schema of its own and drops it. Without a URL they print
`skipped` and pass.

The tests that need Stripe keys (`stripe::`) or a running service
(`live_api::`) are `#[ignore]`d; the Lago ones skip without a Lago.

Changelog entries go in `changelog.d/` (see its README), never in
`CHANGELOG.md`.

### Health Check

```
curl http://localhost:8080/health
```

### Environment Variables

| Variable | Required | Description |
|---|---|---|
| `DATABASE_URL` | Yes | PostgreSQL connection string; the service runs its migrations at start |
| `LISTEN_ADDR` | No | Bind address (default: `0.0.0.0:8080`, Render uses `0.0.0.0:10000`) |
| `AUTH_BASE_URL` | No | Auth0/ZID domain for JWKS (default: `https://zid.zero.tech`) |
| `AUTH_AUDIENCE` | No | JWT audience (default: `z-billing`) |
| `AUTH_COOKIE_SECRET` | No | Shared secret for HS256 token validation (same as aura-network) |
| `SERVICE_API_KEY` | No | The shared service key: every service route, as any service. Warned about at startup; replace it with `SERVICE_API_KEYS` |
| `SERVICE_API_KEYS` | Yes, or `SERVICE_API_KEY` | One key per service, `service:scopes=key` comma-separated, scopes `usage`, `grants` or `usage+grants` (docs/api.md, Authentication) |
| `MAX_USAGE_COST_CENTS` | No | Largest cost one usage event may debit (default 5000, $50) |
| `ADMIN_API_KEY` | No | Admin key for manual credit operations |
| `STRIPE_API_KEY` | No | Stripe secret key for payment processing |
| `STRIPE_WEBHOOK_SECRET` | No | Stripe webhook signing secret |
| `LAGO_API_URL` | No | Lago API endpoint for usage reporting |
| `LAGO_API_KEY` | No | Lago API key |
| `FRONTEND_URL` | No | Checkout redirect URL (default: `http://localhost:3000`) |
| `CORS_ORIGINS` | No | Comma-separated allowed origins, `https://host[:port]` each. Unset allows any origin and logs a warning at startup (docs/api.md, CORS) |
| `MAX_BODY_BYTES` | No | Max request body size (default: 1MB) |
| `REQUEST_TIMEOUT_SECONDS` | No | Request timeout (default: 30) |
| `MIXPANEL_PROJECT_TOKEN` | No | Mixpanel project token for server-side billing analytics |
| `ANTHROPIC_ADMIN_API_KEY` | No | Anthropic Admin API key; when set with Mixpanel, syncs authoritative daily provider cost |
| `LAGO_WEBHOOK_SECRET` | No | Lago webhook signing secret |
| `STRIPE_PRICE_PRO`, `_PRO_LEGACY`, `_CRUSADER`, `_SAGE` | No | Stripe price IDs of the plans |
| `SIGNUP_GRANT_CREDITS`, `REFERRAL_GRANT_CREDITS`, `DAILY_GRANT_<PLAN>` | No | Grant amounts (defaults 5000, 5000, and 50/100/200/400) |
| `REFERRAL_INVITER_CAP` | No | Most referral bonuses one account may receive (default 20) |
| `ZOS_API_URL`, `ZOS_API_INTERNAL_TOKEN` | No | zOS pro-status sync |

`.env.example` lists them all.

---

## Authentication

**User endpoints** (balance, purchases) accept a JWT in the `Authorization: Bearer <token>` header. Both RS256 (Auth0 JWKS) and HS256 (shared secret) tokens are accepted — same token format as aura-network and aura-storage.

**Service endpoints** (usage reporting, grants) use the `X-API-Key` header. A key from `SERVICE_API_KEYS` belongs to one service and opens only its scopes (`usage`, `grants`); the shared `SERVICE_API_KEY` opens both and takes its name from `X-Service-Name`. aura-gateway uses this to check balances and report usage.

**Admin endpoints** (manual credit operations) use `X-Admin-Key` header.

---

## API Reference

See [docs/api.md](docs/api.md) for the full API reference.
See [docs/cost-observability.md](docs/cost-observability.md) for the Mixpanel
provider-cost and margin metric definitions.

---

## Architecture

| Crate | Description |
|---|---|
| **z-billing-core** | Domain types (accounts, credits, pricing, usage events) |
| **z-billing-store** | The `Store` trait, its PostgreSQL backend and migrations, and `MemoryStore` for tests |
| **z-billing-service** | Axum HTTP API server with auth, handlers, Stripe/Lago |
| **z-billing-client** | HTTP client library for service-to-service calls |
| **z-billing-lago** | Lago deployment management via Docker Compose |

---

## Storage

PostgreSQL, with sqlx migrations in `crates/z-billing-store/migrations`:

- **accounts**: user billing accounts (balance, subscription, Stripe and
  Lago IDs, grant timestamps, auto-refill claims)
- **credit_transactions**: the ledger of every balance change (ULID IDs)
- **usage_events**: processed usage events, for idempotency
- **processed_webhooks**: webhook claims, for idempotency

A balance changes only in one database transaction that locks the account
row (`SELECT ... FOR UPDATE`), checks the grant's guard or the balance,
writes the new balance and its ledger row, and commits both or neither.
Saving an account never touches its balance. Settings are edited the same
way: under the row lock, writing only the profile fields, so concurrent
edits keep each other. An auto-refill is claimed under the row lock before
the card is charged, with a Stripe idempotency key per refill, so several
instances charge it once (docs/api.md, Auto-refill). Pools wait at most
10 s for a connection, and each statement times out after 30 s.

---

## License

MIT
