# Profile › Billing

Profile's third area, between Plans and Activity, shows the signed-in
user's billing from z-billing (`repos/z-billing`): their credits
(balance and usage), their plan and current billing period, their
credit history and their card payments. It shows in the terminal UI and,
because the desktop paints the same `App`, in the window.

## Data path

```mermaid
sequenceDiagram
    participant UI as Profile › Billing (aura-ui-terminal)
    participant S as Session (aura-app event_loop/billing)
    participant G as aura-gateway /v1/billing/*
    participant Z as z-billing (user endpoints)
    UI->>S: UiEvent::Billing(Load)
    S->>G: GET account (zOS token)
    G->>Z: GET /v1/accounts/me (same token)
    par
        S->>G: GET subscription
        S->>G: GET transactions?limit=50
        S->>G: GET payments?limit=10
    end
    G-->>S: z-billing's status and JSON, unchanged
    S-->>UI: UiCommand::Billing(Loaded | SignedOut | Failed)
```

- The app reads billing where it already sends authenticated calls: the
  gateway at `AURA_GATEWAY_URL` (`aura_config::gateway_env::gateway_url`,
  default `https://aura-router.onrender.com`), signed in with the
  session's zOS token (the agent loop's `auth_token`, which also carries
  an `AURA_GATEWAY_JWT`). It opens no connection to z-billing.
- The gateway's four routes (`repos/aura-gateway/docs/api.md`, Billing)
  check the token, forward the **caller's own** token to z-billing's
  user endpoint and pass the answer back unchanged, so z-billing decides
  what a user may read. They take only `limit` and `offset`, capped.
- The account is read first, because that read creates a billing
  account that does not exist yet; the other three are read together.
  Each read has a 15 s timeout (the gateway gives z-billing 10 s).
- `event_loop/billing/wire.rs` mirrors z-billing's JSON, fields added
  later defaulting so an older z-billing still reads, and `map.rs` maps
  it to `aura_ui::events::BillingSnapshot`: RFC 3339 times to
  milliseconds, transaction types and subscription statuses to enums
  (unknown ones kept by name).

## States

| State | When | What the page says |
|-------|------|--------------------|
| Loading | The first read is under way | `Loading your billing…` |
| Signed out | The session has no zOS token | `Sign in to zOS to see your credits and billing …` |
| Failed | The account, subscription or history read failed | Why, in the failure colour, then `Press r to try again.` |
| Loaded | Everything read | Credits, Plan, History, Payments |

Failures say what to do: a refused token says sign out and in again, a
gateway without the routes (a `404` with no error body) says that
gateway does not serve billing yet, and an unreachable gateway or
z-billing (`502`, `503`, `504`, no connection) says billing is
unavailable right now.

Inside a loaded page, each empty part says so on its own: a free account
reads `No subscription: free plan, N credits each month.`, no history
`No credit activity yet.` and no payments `No payments yet.` Payments
fail on their own: z-billing's `404` there means the user has no Stripe
customer, so none; any other failure (Stripe not configured, Stripe
down) is a muted line in Payments and the rest of the page shows.

## When it loads

- Billing coming into view (picking the area, or bringing Profile to the
  front on it) loads it when nothing is loaded, the last load is 60 s
  old or more (`RELOAD_AFTER`), or the last one failed or found nobody
  signed in.
- `r` loads it again, from the list of areas or the page.
- A change of who is signed in (the user or the zOS user id in
  `SetModels`) forgets the page, and loads it again if it is in view.
- While a load is under way the last page loaded stays on screen. An
  answer that arrives when no load is under way is dropped.

## Keys and pointer

Billing has nothing to pick. Enter, Right or Tab move into the page,
where Up and Down scroll a row, Page Up and Page Down ten, Home and End
to the top and bottom, and Esc, Tab or `q` go back to the list. The
wheel over the page scrolls three rows. The scroll is kept so the
page's last row never rises above the body's bottom.

## Decisions

- **Through the gateway, as pass-through reads.** The gateway already
  holds z-billing's address (`Z_BILLING_URL`) and is where the app's
  authenticated calls go; forwarding the user's own token keeps
  authorization in z-billing and keeps the gateway's service key out of
  user reads.
- **One small z-billing change.** `GET /v1/subscriptions/me` also
  reports `status`, `current_period_start` and `monthly_price_cents`
  (additive). Without them the page could not show when the period
  began, a subscription cancelled at period end, or a past-due one.
  Against an older z-billing the page shows a subscriber as active, the
  period without its start and no price.
- **Usage.** `Used this period` sums the loaded `usage` transactions
  since the subscription's period start; a free account, which has no
  period, shows `Used, last 30 days`. The row shows only when the loaded
  history (the latest 50) reaches back to the window's start, so it is
  never short; lifetime used, granted and bought always show.
- **Credits read as credits, with dollars beside them.** One credit is
  one cent, so `12,345 credits` is `$123.45`.
- **A zui component, as Dev's Features page is.** The widgets' `Billing`
  (`docs/design-system.md`) takes display-ready texts from the host
  (`app/profile/billing/summary.rs`) and uses zui-kit's `ListHeading`
  for its section headings.

## Subscribing and cancelling (next)

The page leaves room for them; nothing is wired yet:

- **Where:** the empty row keyed `billing/plan/actions` under the plan's
  facts (`components::billing::actions_key`). Its buttons become the
  page's first pickable targets, and the component's `Message` (now
  `()`) says which was pressed.
- **Requests:** new `BillingRequest` variants (subscribe to a plan,
  cancel), answered with the updated `Loaded` page or `Failed`.
- **Gateway:** `POST` routes beside the reads, forwarding to z-billing's
  `/v1/subscriptions/checkout` (a Stripe Checkout URL the app opens in
  the browser), `/v1/subscriptions/portal` and the cancel endpoint, with
  the user's token as the reads do.
- **States:** a cancelled subscription already reads `cancelled` with
  `Ends <date>`, so cancelling needs no new look.

## Where it lives

- `z-billing`: `handlers/subscriptions.rs` (`status`).
- `aura-gateway`: `crates/server/src/handlers/billing/`.
- `aura-ui`: `events/views/billing.rs`, `UiEvent::Billing`,
  `UiCommand::Billing`.
- `aura-config`: `gateway_env::gateway_url`.
- `aura-app`: `event_loop/billing/` (`client.rs`, `wire.rs`, `map.rs`).
- `aura-ui-widgets`: `components/billing/`.
- `aura-ui-terminal`: `app/profile/billing/` (state, keys, summary) and
  `renderer/shell/billing.rs`; goldens in
  `src/app/tests/golden/profile/`.
