# Profile › Billing

Profile's third area, between Plans and Activity, shows the signed-in
user's billing from z-billing (`repos/z-billing`): their credits
(balance and usage), their plan and current billing period, their
credit history and their card payments. From the plan they subscribe to
a paid plan, manage it in Stripe or cancel it. It shows in the terminal
UI and, because the desktop paints the same `App`, in the window.

For the status of the requested ZERO Payments connection, local integration test and rollout prerequisites, see [ZERO Payments handoff](zero-payments-integration.md).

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
    G-->>S: Successful JSON or a sanitized error
    S-->>UI: UiCommand::Billing(Loaded | SignedOut | Failed)
```

- The app reads billing where it already sends authenticated calls: the
  gateway at `AURA_GATEWAY_URL` (`aura_config::gateway_env::gateway_url`,
  default `https://aura-router.onrender.com`), signed in with the
  session's zOS token (the agent loop's `auth_token`, which also carries
  an `AURA_GATEWAY_JWT`). It opens no connection to z-billing.
- The gateway's four read routes (`repos/aura-gateway/docs/api.md`, Billing)
  check the token, forward the **caller's own** token to z-billing's
  user endpoint and pass successful JSON back unchanged, so z-billing decides
  what a user may read. They take only `limit` and `offset`, capped.
- Profile uses the gateway in source; this does not establish how other
  clients reach billing.
- Profile reads the account first, then reads the other three together.
  The first GET creates the billing account if it is absent. Before any
  authenticated, read-only Profile check in nonproduction, confirm from
  existing records that the test user already has a billing account there.
  If that cannot be confirmed, skip the check and leave the gate open;
  do not open Profile or use the GET to find out.
  Each read has a 15 s timeout (the gateway gives z-billing 10 s).
- `event_loop/billing/wire.rs` mirrors z-billing's JSON, fields added
  later defaulting so an older z-billing still reads, and `map.rs` maps
  it to `aura_ui::events::BillingSnapshot`: RFC 3339 times to
  milliseconds, transaction types and subscription statuses to enums
  (unknown ones kept by name).

## Billing cutover gates

**Release on hold.** Keep production unchanged. All gates below remain open
until supporting evidence is attached; this checklist does not authorize deployment.
See the [caller inventory, fixture results and access requests](billing-cutover-evidence.md) before repeating checks.

ENG41 reported that billing candidate `aa0a7f6de87d` built but was not
deployed. Upstream checks returned only unauthenticated responses, and earlier
gateway reads returned `404`. Neither shows that a signed-in user can read
billing through the gateway.

- [ ] **Caller inventory:** Gateway-only browser access is a proposal, not
  an approved policy. The Profile path above describes one client, not all
  callers. Identify direct browser dependencies in the inventory and flag
  any that conflict with the proposal for resolution before cutover.
- [ ] **Browser read checks:** In nonproduction, demonstrate both that a
  signed-in test user can read their billing through the gateway and that
  a browser on an unapproved origin cannot read a credentialed billing
  response directly from z-billing. Attach both results. ENG41 found that
  leaving `CORS_ORIGINS` unset on the candidate permits credentialed
  cross-origin reads; a blank setting is not evidence of denial.
- [ ] **Gateway recovery:** ENG39 identified fallback deployment
  `dep-datu9mue0cbs73d3avj0` but did not confirm it is retained. Verify
  the artifact is still available for rollback. Rolling back the artifact
  does not restore source or build settings: attach a rehearsal record
  showing those settings were separately restored to their known-good values.
- [ ] **Billing recovery:** ENG41 reported that point-in-time recovery is
  available, but no restore and reconciliation has been rehearsed across
  migrations `0005` and `0006`. Restore in isolation and record the restore
  point, schema version and compatible billing application version. Attach
  a reconciliation of restored account balances against ledger records and
  account for transactions after the restore point. Resolve discrepancies
  before closing this gate.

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

Enter, Right or Tab move into the page, which picks the plan's first
button. There Up and Down scroll a row, Page Up and Page Down ten, Home
and End to the top and bottom; Left and Right (or `h` and `l`) move the
pick among the plan's buttons and Enter or Space press it; Esc, Tab or
`q` go back to the list. While Cancel plan asks to confirm, `y` cancels
and `n` or Esc keep the plan. The wheel over the page scrolls three
rows, the pointer lights a button it is over and a click presses it.
The scroll is kept so the page's last row never rises above the body's
bottom.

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

## Subscribing and cancelling

The plans are z-billing's (`z-billing-core/src/account.rs`):

| Plan | Price | Credits a month | How |
|------|-------|-----------------|-----|
| Mortal | free | 2,500 | everyone without a subscription |
| Pro | $20 a month | 5,000 | Stripe Checkout |
| Crusader | $60 a month | 12,000 | Stripe Checkout |
| Sage | $200 a month | 40,000 | Stripe Checkout |

```mermaid
sequenceDiagram
    participant UI as Profile › Billing
    participant S as Session (event_loop/billing/actions.rs)
    participant G as aura-gateway
    participant Z as z-billing
    participant B as Browser (Stripe)
    UI->>S: Act(Subscribe(Pro))
    S->>G: POST /v1/billing/subscription/checkout {"plan":"pro"}
    G->>Z: POST /v1/subscriptions/checkout (user's token)
    Z-->>S: {"url"}
    S->>B: open the https link
    S-->>UI: Action(Opened)
    B->>Z: user pays; Stripe's webhook sets the subscription
    loop every 5 s, at most 30 min
        S->>G: GET /v1/billing/subscription
    end
    S-->>UI: Action(Done)
    UI->>S: Load (the page reloads)
```

- **Where:** the plan's actions (`components::billing::PlanActions`,
  keyed `billing/plan/actions`), under its facts and note. A free account
  gets a row per paid plan, its price and credits and a Subscribe
  button. An active or past-due plan gets Manage in Stripe and Cancel
  plan; a cancelled one Manage in Stripe alone (resuming and changing
  plans are the portal's).
- **Requests:** `BillingRequest::Act(BillingAction)`: `Subscribe(plan)`,
  `Manage` or `Cancel`, answered by `BillingUpdate::Action` with an
  `ActionOutcome`: `Opened`, `Done`, `NotYet` or
  `Failed(why)`.
- **Subscribe:** the gateway's checkout route gives a Stripe Checkout
  link, which the session opens in the browser, then reads the
  subscription every 5 s for up to 30 min until one exists (`Done`),
  else `NotYet`.
- **Manage:** the portal route gives the Stripe Customer Portal's link,
  opened the same way; nothing is watched, `r` reloads after changes.
- **Cancel:** asks in the page first, then posts the cancel, which ends
  the plan with its period, and reads the subscription every 2 s for up
  to 2 min until it reads cancelled or gone (`Done`), else `NotYet`.
- **Watching ends** on `Done`, on time running out, on a refused token or
  a gateway without the route (`Failed`), or when a newer action aborts
  it: one action runs at a time (`LoopState::billing_watch`). Other read
  failures are passing and the watch goes on.
- `Done` loads the page again, so the buttons follow the new plan.

### States

| Stage | Buttons | Line |
|-------|---------|------|
| Idle | as the plan gets them | none |
| Confirming | Keep plan (picked), Cancel plan | `Cancel your Pro plan? It stays on until Jul 15, 2025, then does not renew. Nothing is charged.` |
| Pending | the same, disabled | `Opening Stripe Checkout for Pro…`, `Opening the Stripe billing portal…` or `Cancelling your plan…`, muted |
| Opened | disabled while watching checkout; enabled after portal launch | `Finish subscribing to Pro in Stripe Checkout in your browser. …`; the portal's says press r after changes |
| Done | the reloaded plan's | `You are subscribed to Pro.` or `Your plan is cancelled. It stays on until …`, in the success colour |
| NotYet | as the plan gets them | Stripe has not reported it yet; press r to reload, in the warning colour |
| Failed | as the plan gets them | why, in the failure colour: a sanitized refusal, missing capability, refused token or unavailable billing service |

Replies carry a nonsecret sign-in generation. A reply from the previous identity cannot populate the new page, and a queued action is checked against the session before dispatch. An answer is taken only while the page waits for that same action; any
other is dropped. `r` clears an outcome already shown. A change of who
is signed in forgets the stage with the page.

### Decisions

- **Nothing charges money without the user confirming in Stripe.**
  Subscribing goes only through Stripe Checkout and plan changes through
  the Stripe Customer Portal, both opened in the browser. zOS's inline
  `POST /api/subscriptions/zero-pro`, which charges a card with no
  Stripe page, is not used; it sells the same Pro price.
- **Cancelling asks first, in the page,** with Keep plan picked, so a
  stray Enter never cancels. It ends the plan with its period, which
  charges nothing, through z-billing's existing
  `/api/subscriptions/cancel`.
- **No z-billing change.** z-billing marks a subscription cancelled when
  Stripe's webhook arrives. Writing the status itself would race that
  webhook (and RUS612's review of z-billing), so the session watches
  the subscription until it shows the change, for both actions.
- **The page updates on its own** after a change: the watch's `Done`
  reloads it.
- **Prices in the app are a display copy** of z-billing-core's
  constants (`PaidPlan`); Stripe Checkout shows the price that is
  charged.
- **Hosted links are session secrets.** The app opens only HTTPS links to
  `checkout.stripe.com` for checkout and `billing.stripe.com` for the portal.
  If the browser cannot be started the action fails without showing the URL.
- **A missing token fails the action** (`Sign in to zOS first`) rather
  than answering `SignedOut`, so the page keeps what it shows.
- **The gateway builds checkout's body** from a plan it knows, so a plan
  z-billing does not sell is `400` there and nothing else the app sends
  reaches z-billing.

## Where it lives

- `z-billing`: `handlers/subscriptions.rs` (`status`).
- `aura-gateway`: `crates/server/src/handlers/billing/` (`actions.rs`
  for the `POST` routes).
- `aura-ui`: `events/views/billing.rs` and `billing_actions.rs`,
  `UiEvent::Billing`, `UiCommand::Billing`.
- `aura-config`: `gateway_env::gateway_url`.
- `aura-app`: `event_loop/billing/` (`client.rs`, `wire.rs`, `map.rs`,
  `actions.rs`).
- `aura-ui-widgets`: `components/billing/` (`actions.rs` the plan's
  actions).
- `aura-ui-terminal`: `app/profile/billing/` (state, actions, keys,
  summary) and `renderer/shell/billing.rs`; goldens in
  `src/app/tests/golden/profile/` (`billing.*`).
