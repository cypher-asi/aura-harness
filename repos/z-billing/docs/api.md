# z-billing HTTP API

The API of `z-billing-service`. All bodies are JSON. Amounts are integer
cents, and 1 Z credit = 1 cent = $0.01. Timestamps are RFC 3339 strings.

Base URL: `Z_BILLING_URL` in the gateway's settings (Render serves it on port
10000).

## Authentication

| Kind | How | Used by |
|---|---|---|
| User | `Authorization: Bearer <JWT>`. An RS256 token checked against `AUTH_BASE_URL/.well-known/jwks.json` with audience `AUTH_AUDIENCE`, or a zOS self-signed HS256 token (header `kid` = the zOS self-signed kid, secret `AUTH_COOKIE_SECRET`). The user ID is the `id` claim, else `sub`, and must be a UUID. | the Profile app, zOS |
| Service | `X-API-Key: <key>`. A key from `SERVICE_API_KEYS` belongs to one service: the request acts as that service (logged and stored as the usage source) whatever `X-Service-Name` says, and gets 403 on a route outside the key's scopes. The shared `SERVICE_API_KEY` opens every service route and takes its name from the optional `X-Service-Name`. | aura-gateway (`Z_BILLING_API_KEY`) |
| Admin | `X-Admin-Key: <ADMIN_API_KEY>`, plus optional `X-Admin-Id` for the audit log. | operators |
| Webhook | A signature header, checked against the raw body (below). | Stripe, Lago |

A missing or wrong credential gives 401. Keys are compared in constant
time, and a key that isn't configured lets nobody in. No test bypass
exists: `Bearer test-token:<id>` is just an invalid token.

`SERVICE_API_KEYS` is a comma-separated list of `service:scopes=key`
entries, such as `aura-gateway:usage=k1,aura-network:grants=k2`. The scopes
are `usage` (`/v1/usage`, `/batch`, `/quote`, `/check`), `grants`
(`/v1/credits/signup-grant`, `/daily-grant`, `/referral-grant`) or both
joined with `+`. An entry that doesn't parse, or repeats another's key, is
ignored with a startup warning that names its service but not its key.
While `SERVICE_API_KEY` is set the service warns at startup: anyone holding
it can call every service route as any service.

## Errors

Every error has this body:

```json
{ "error": { "code": "insufficient_credits", "message": "…", "details": { "balance": 10, "required": 25 } } }
```

`details` is only present for `insufficient_credits`.

| Status | `code` | When |
|---|---|---|
| 400 | `bad_request` | Invalid input: a bad UUID, an amount out of range, an empty `event_id`, a bad webhook signature. |
| 401 | `unauthorized` | Missing or invalid credentials. |
| 403 | `forbidden` | A service key used on a route outside its scopes. |
| 402 | `insufficient_credits` | The balance is below a usage event's cost. Nothing is debited. |
| 404 | `not_found` | No billing account, or nothing to act on. |
| 409 | `conflict` | The account already exists, or an account with history can't be deleted. |
| 409 | `duplicate_event` | A usage `event_id` that was already processed. |
| 400, 415, 422 | (axum's plain-text rejection) | The body isn't JSON, isn't sent as `application/json`, or doesn't have the fields the route expects. |
| 500 | `internal_error` | Store or configuration failure. The message is generic and the detail is logged. |
| 502 | `external_service_error` | Stripe failed, or isn't configured for a payment route. |

## CORS

`CORS_ORIGINS` lists the browser origins allowed to call the API,
comma-separated: `https://app.zero.tech,https://zos.zero.tech`. Each entry
must be `http(s)://host[:port]`; it is trimmed, lower-cased and stripped of
a trailing `/`, and an entry that isn't an origin is ignored with a startup
warning. Credentials are allowed for the listed origins.

Without the setting, any origin is allowed (the request's origin is
mirrored, with credentials), as before, and the service warns at startup.
`*` does the same on purpose. A list whose every entry was ignored allows
no origin.

## Health and pages

| Route | Auth | Response |
|---|---|---|
| `GET /health` | none | `{"status":"ok","service":"z-billing","version":"0.1.0"}` |
| `GET /checkout/success`, `GET /checkout/cancelled` | none | Static HTML pages Stripe Checkout returns to. |

## Accounts (user)

`Account` is this object:

```json
{
  "user_id": "uuid",
  "balance_cents": 1234,
  "balance_formatted": "$12.34",
  "lifetime_purchased_cents": 2000,
  "lifetime_granted_cents": 7550,
  "lifetime_used_cents": 8316,
  "plan": "mortal | pro | crusader | sage",
  "auto_refill_enabled": false,
  "created_at": "2026-12-06T08:00:00+00:00"
}
```

| Route | Body | Response |
|---|---|---|
| `POST /v1/accounts` | `{"email": "optional"}` | `Account`. It also creates Stripe and Lago customers when those are configured; a failure there is logged, not returned. 409 if the account exists. |
| `GET /v1/accounts/me` | | `Account`. The account is created with a zero balance if missing. |
| `DELETE /v1/accounts/me` | | `{"deleted": true}`. 404 if there is no account, and 409 `conflict` if it has transactions, which are kept for the audit trail. |

## Credits (user)

| Route | Body or query | Response |
|---|---|---|
| `GET /v1/credits/balance` | | `{"balance_cents", "balance_formatted", "plan"}`. Runs the lazy monthly and daily grants first. 404 without an account. |
| `GET /v1/credits/transactions` | `?limit=50&offset=0` (limit at most 100) | `{"transactions": [Transaction], "has_more": bool}`, newest first. |
| `POST /v1/credits/purchase` | `{"amount_usd": 10.0}` ($5 to $1000) | `{"checkout_url", "session_id"}`: a Stripe Checkout session. The credits arrive with the `checkout.session.completed` webhook. |
| `POST /v1/credits/auto-refill` | `{"enabled": true, "trigger_below_cents": 500, "refill_amount_cents": 2500}` | `{"auto_refill": {"enabled", "trigger_below_cents", "refill_amount_cents"}}`. The trigger must be at least 100. The amount must be 500 to 100000. Omitted values default to 500 and 2500. |
| `GET /v1/payments` | `?limit=10` (at most 100) | `{"payments": [{"id", "amount_cents", "amount_formatted", "currency", "status", "description", "created_at"}], "has_more"}` from Stripe. 404 without a Stripe customer. |

`Transaction`:

```json
{ "id": "ULID", "amount_cents": -25, "transaction_type": "usage", "balance_after_cents": 975,
  "description": "LLM usage: …", "created_at": "…" }
```

`transaction_type` is one of `purchase`, `usage`, `subscriptiongrant`,
`refund`, `bonus`, `autorefill`, `signupgrant`, `dailygrant`,
`referralbonus` or `monthlyallowance`. These names are lower case with no
separators, as the API has always sent them.

### Auto-refill

When a usage charge leaves the balance below `trigger_below_cents`, the
service charges the customer's saved card `refill_amount_cents` (off
session, through Stripe) and credits it as an `autorefill` transaction.
It charges at most once per refill however many instances see the low
balance:

- The account numbers its refills. Before charging, an instance claims
  the refill under the account's row lock; a refill that is claimed (for
  less than 10 minutes), not due, or already paid is left alone. A claim
  left by a crashed instance can be taken after 10 minutes.
- The charge carries the Stripe `Idempotency-Key`
  `z-billing-auto-refill-<user_id>-<refill number>`, the same from every
  instance and every attempt.
- An answer that rules out a charge (a declined card, a 4xx other than
  409 and 429) ends the refill; the next one gets a new number and key.
  An unknown outcome (no answer, a 5xx, 409, 429) is retried once with
  the same key, and if still unknown the refill keeps its number, key and
  amount: the next attempt gets Stripe's first answer back instead of a
  second charge.
- A paid refill is credited in the same transaction that moves the
  account to its next refill number, so it is credited once.

Stripe keeps an idempotency key for 24 hours. A charge whose outcome was
unknown, that went through, and that isn't retried within that time (no
low-balance usage meanwhile) stays in Stripe without being credited; its
PaymentIntent has `metadata[type] = auto_refill`.

### Grants

The guards below are checked under the account's row lock, so concurrent
requests can't grant twice.

- **Signup**: once per account, `SIGNUP_GRANT_CREDITS` (5000).
- **Daily**: once per UTC day, after the signup grant, by plan:
  `DAILY_GRANT_MORTAL` (50), `_PRO` (100), `_CRUSADER` (200) or `_SAGE` (400).
  It is granted on the first balance check or balance read of the day, and
  unused daily credits don't carry over.
- **Monthly allowance**: after the signup grant, when the last one was 30 or
  more days ago, and only if the open billing period hasn't had one. The
  amounts are Mortal 2500, Pro 5000, Crusader 12000 and Sage 40000. A paid
  renewal (`invoice.paid`) grants it directly.
- **Referral**: once per invitee, `REFERRAL_GRANT_CREDITS` (5000) to both
  sides. The record is the invitee's `referred_by`, set once by its signup
  grant. It is paid when the referred user first subscribes, or through
  `/v1/credits/referral-grant`. An account receives at most
  `REFERRAL_INVITER_CAP` (20) referral bonuses, its own invitee bonus
  included; past that an inviter gets nothing while its invitees still get
  theirs.

## Credits (service and admin)

| Route | Auth | Body | Response |
|---|---|---|---|
| `POST /v1/credits/signup-grant` | service | `{"user_id", "is_zero_pro": false, "referred_by": "uuid or null"}` | `{"granted": true, "amount_cents", "balance_cents"}` or `{"granted": false, "reason": "already_granted", "balance_cents"}` |
| `POST /v1/credits/daily-grant` | service | `{"user_id"}` | `{"granted": true, "amount_cents", "balance_cents"}` or `{"granted": false, "reason": "already_granted_today", "balance_cents"}`. 404 without an account. |
| `POST /v1/credits/referral-grant` | service | `{"inviter_user_id", "invitee_user_id"}` | `{"granted": true, "invitee_amount_cents", "inviter_amount_cents", "invitee_balance_cents", "inviter_balance_cents"}`, with `inviter_amount_cents` 0 once the inviter is at its cap; or `{"granted": false, "reason"}`, `reason` being `already_granted`, `invitee_not_signed_up` (no signup grant yet) or `not_referred_by_inviter` (the invitee's `referred_by` isn't the inviter). 404 without an invitee account; 400 if the two are the same user. |
| `POST /v1/credits/add` | admin | `{"user_id", "amount_cents": 500, "reason": "…"}` | `{"balance_cents", "transaction_id"}`. The amount must be positive. 404 without an account. |

## Usage (service)

These are the gateway's routes. `metric` is one of:

```json
{ "type": "llm_tokens", "provider": "anthropic", "model": "claude-sonnet-4-6", "input_tokens": 1000, "output_tokens": 200 }
{ "type": "compute", "cpu_hours": 1.5, "memory_gb_hours": 3.0 }
{ "type": "api_calls", "endpoint": "/v1/x", "count": 2000 }
```

| Route | Body | Response |
|---|---|---|
| `POST /v1/usage/check` | `{"user_id", "required_cents": 0, "provider"?, "model"?, "zero_pro_user"?}` | `{"sufficient", "balance_cents", "required_cents"}`. Creates the account if missing and runs the lazy grants. With `required_cents <= 0` and a provider and model, the requirement is that model's minimum reserve. |
| `POST /v1/usage` | `{"event_id", "user_id", "agent_id"?, "metric", "cost_cents"?, "zero_pro_user"?, "metadata"?}` | `{"success": true, "balance_cents", "cost_cents", "transaction_id"}`. Debits `cost_cents` when given, else z-billing's own price for the metric. Creates the account if missing. |
| `POST /v1/usage/batch` | `{"events": [usage body, …]}` | `{"results": [{"event_id", "success", "error"?, "cost_cents"?}], "processed", "failed"}`. Each event stands alone. Unlike the single route, an account must exist. |
| `POST /v1/usage/quote` | `{"metric", "zero_pro_user"?}` | `{"cost_cents", "currency": "USD_CENTS"}`. Nothing is written. |

Usage rules:

- `event_id` is the idempotency key, 1 to 256 bytes. A repeat gives 409
  `duplicate_event`, including one sent concurrently with the first.
- The cost, given as `cost_cents` or priced by z-billing, must be 0 to
  `MAX_USAGE_COST_CENTS` (5000, $50); otherwise 400 and nothing is written.
  The gateway's dearest single charge today is about $20 (a 1M-token
  call to the dearest model) and its dearest video about $7.
- With too few credits the request gets 402, and nothing is written, so the
  same `event_id` can be retried later.
- `zero_pro_user` is also read from `metadata` (`zero_pro_user`,
  `zeroProUser`, `is_zero_pro` or `isZeroPro`).

## Subscriptions (user)

| Route | Body | Response |
|---|---|---|
| `POST /v1/subscriptions/checkout` | `{"plan": "pro" \| "crusader" \| "sage"}` | `{"url"}`: a Stripe Checkout session for the plan. 400 if the user already has a subscription; use the portal to change plans. |
| `POST /v1/subscriptions/portal` | | `{"url"}`: the Stripe Customer Portal. 400 without a Stripe customer. |
| `GET /v1/subscriptions/me` | | `{"plan", "is_subscribed", "monthly_credits", "monthly_price_cents", "status"?, "current_period_start"?, "current_period_end"?}`. `status` (`active`, `cancelled` until the period ends, `past_due`) and the period are there only with a subscription; `monthly_price_cents` is 0 on the free plan. 404 without an account. |

zOS-compatible routes (camelCase, as the zOS billing module expects):

| Route | Body | Response |
|---|---|---|
| `POST /api/subscriptions/zero-pro` | `{"billingDetails": {"email"?, "name"?, "address"?}, "paymentMethodId"}` | `{"subscriptionId", "clientSecret", "status"}` |
| `GET /api/subscriptions/status` | | `{"subscription": null \| {"status": "active" \| "cancelled" \| "past_due", "type": "ZERO", "stripeSubscriptionId", "currentPeriodEnd"}}` |
| `POST /api/subscriptions/cancel` | | `{"cancelled": true}`: the subscription cancels at the end of its period. |

## Balance WebSocket

`GET /ws/balance?token=<JWT>` upgrades to a WebSocket. A browser can't set
headers on a WebSocket upgrade, so the token goes in the query. The socket
receives the user's own balance changes:

```json
{ "type": "balance.updated", "userId": "uuid", "balanceCents": 975, "balanceFormatted": "$9.75" }
```

A ping is sent every 30 s.

## Webhooks

Both routes return `{"received": true}`. A delivery that was already
handled, or is being handled right now, is acknowledged without being
handled again. A handler that fails returns its error and releases the
event, so the sender's retry is handled. A claim left by a crashed handler
can be taken again after 10 minutes.

| Route | Signature | Events handled |
|---|---|---|
| `POST /webhooks/stripe` | `Stripe-Signature: t=…,v1=…`: an HMAC-SHA256 of `"{t}.{body}"` under `STRIPE_WEBHOOK_SECRET`. A timestamp more than 300 s old is a replay and gets 400. | `checkout.session.completed` (credit purchase, or linking a subscription's customer), `customer.subscription.created` / `.updated` / `.deleted`, `invoice.paid` (monthly credits), `invoice.payment_failed`, `payment_intent.succeeded` (logged) |
| `POST /webhooks/lago` | `X-Lago-Signature`: an HMAC-SHA256 of the body under `LAGO_WEBHOOK_SECRET`, in base64 (Lago's format) or hex | `subscription.started` (credits), `subscription.terminated`, `invoice.created`, `subscription.usage_threshold_reached` (logged) |

Without the webhook secret configured, a route answers 500 and handles
nothing.

## Changes in this review

These went in with the review of December 2026. The routes and the JSON
shapes the gateway and the Profile app read are unchanged.

Behaviour changes, each a bug fix:

- **Credits can't be lost or doubled under concurrency.** Before, a grant
  wrote the whole account back after crediting it, overwriting any usage
  debit in between, so that usage was free. Grants now credit once under
  the row lock, and saving an account never changes its balance.
- **Concurrent duplicates.** A usage event sent twice at once gives 409
  `duplicate_event` for the second, where it used to be a 500. A webhook
  delivered twice at once credits once.
- **Deleting an account with transactions** gives 409 `conflict` instead of
  a 500.
- **Stripe webhooks** older than 5 minutes get 400, as replays.
- **Lago webhooks** accept base64 signatures (what Lago sends) as well as
  hex. A Lago event without a `lago_id` is deduplicated by a hash of its
  body; before, the second such event of each type was dropped as a
  duplicate.
- **`lifetime_granted_cents`** now counts grants (signup, daily, monthly,
  referral, bonus). Before, every credit went to
  `lifetime_purchased_cents`, which now counts only purchases and
  auto-refills. Counts stored before this change keep their old values.
- **A paid checkout for a user without an account** creates the account and
  credits it, where it used to fail with 404 and be retried by Stripe.
- **`POST /v1/credits/purchase`** refuses a non-numeric `amount_usd`. It
  rounds to whole cents before checking the $5 to $1000 range.
- **`POST /v1/credits/auto-refill`** refuses a refill amount above $1000,
  the same ceiling as a purchase.
- **`POST /v1/usage` and `/batch`** refuse an empty `event_id`, or one over
  256 bytes, with 400.
- **Auto-refill** charges the card at most once at a time per user, and
  checks the balance again before it charges.
- **`Bearer test-token:<id>`** never authenticates. The bypass was only
  compiled into test builds before.
- **Balance WebSocket** messages now always carry `balanceFormatted`. A
  message that isn't about the user is never forwarded.

## Changes after the review

The three items the review left open, closed in December 2026. Routes and
response shapes are unchanged.

- **Auto-refill charges once per refill across instances** (see
  [Auto-refill](#auto-refill)). Before, only a per-process set guarded it,
  so two instances could each charge, and a retried call had no
  idempotency key. The claim lives in three `accounts` columns (migration
  `0006_auto_refill_claims.sql`: `auto_refill_seq`,
  `auto_refill_claimed_at`, `auto_refill_amount_cents`); the per-process
  set stays only to spare the database a burst of claims.
- **`CORS_ORIGINS` is validated** (see [CORS](#cors)). Missing, it keeps
  the old allow-any behaviour but warns at startup; set it to the real
  list when Render deploys from this repo. Entries with a trailing `/`
  used to match nothing, and bad entries were dropped silently.
- **Concurrent settings edits keep each other.** Each settings write (the
  auto-refill route, signup's ZERO Pro flag and referrer, the Stripe
  subscription and customer webhooks, the zOS subscribe flow) runs as
  `Store::edit_account`: one transaction that locks the account row,
  applies the change to the row as it is now and writes only the profile
  fields. Before, each wrote back the whole profile it had read, so a
  webhook and a user change at the same moment could undo one another.
  We chose the row lock over a version check: the handlers only set
  fields, so nothing needs a retry loop or a new column. The balance is
  never written by an edit.

## Limits on a stolen service key

The service keys were likely exposed in a breach (December 2026). Until
then a key holder could mint referral credits without limit and debit any
amount from any user. What changed, and what callers must know:

- **Referral grants need the invitee's record.** `/v1/credits/referral-grant`
  pays only when the invitee's account exists, has had its signup grant,
  and names the inviter in `referred_by` (written once, by that grant).
  Before, any pair of user IDs was paid, so fresh invitee IDs minted
  credits for one inviter without end. A caller that sends the grant
  before the signup grant now gets `granted: false`
  (`invitee_not_signed_up`): send the signup grant, with `referred_by`,
  first.
- **An inviter's referral bonuses are capped** at `REFERRAL_INVITER_CAP`
  (20), on this route and on the first-subscription path alike. The cap is
  a store guard (`CreditGuard::ReferralsBelow`) that counts the account's
  `referral_bonus` ledger rows under its row lock, so parallel grants
  can't pass it; no migration was needed. Bonuses already paid count, so
  an account already past the cap earns no more.
- **A usage cost is bounded** by `MAX_USAGE_COST_CENTS` (5000), whether
  the caller sent it or z-billing priced it from token counts; a negative
  cost was already refused.
- **Per-service keys** (`SERVICE_API_KEYS`, see
  [Authentication](#authentication)) bind a key to its service and its
  scopes. The gateway should get a `usage`-only key and the grants caller
  a `grants`-only key, so a leaked gateway key can't mint grants and a
  leaked grants key can't debit. The shared `SERVICE_API_KEY` keeps
  working, and warns at startup, until every caller has moved.

Still open: a service key acts for any user. A usage key can debit any
user's balance, up to `MAX_USAGE_COST_CENTS` per event, and a grants key
can still give signup grants to new user IDs, each of which can then
refer up to the cap. Closing that needs the caller to prove the user,
for example by forwarding the user's token for z-billing to check against
`user_id`, which the gateway doesn't send today. Rotating the exposed keys
is the immediate step.
