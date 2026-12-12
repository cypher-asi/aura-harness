---
name: 'Profile app: Billing section'
overview: 'Add Profile › Billing to the terminal UI and the desktop (which paints the same cells): credits balance and usage, the current plan and billing period, credit history and payments from the old billing service, read through new authenticated pass-through routes on aura-gateway and drawn as a zui component, with deliberate loading, empty, signed-out and error states.'
created_at: 2026-12-06T08:18:12Z
author: 45aae18233c312caa947c410f4f09b61f72753f48710682cf5aab0443f085815
model: claude/claude-opus-5-5
machine: aura-rus611-45aa
todos:
- id: billing-service
  content: 'the old billing service: add status, period start and price to /v1/subscriptions/me, with a test and a changelog, in its own commit'
  status: pending
  phase: 'Phase 1: the old billing service'
- id: gateway
  content: 'aura-gateway: authenticated /v1/billing/* pass-through routes, with tests, docs/api.md and a changelog'
  status: pending
  phase: 'Phase 2: aura-gateway'
- id: types
  content: aura-ui billing views, UiEvent/UiCommand::Billing, aura-config gateway_url()
  status: pending
  phase: 'Phase 3: shared types'
- id: session
  content: 'aura-app event_loop/billing: client, wire, map, handler, with tests'
  status: pending
  phase: 'Phase 4: session side'
- id: widget
  content: aura-ui-widgets Billing zui component (props, view, style, tests)
  status: pending
  phase: 'Phase 5: page'
- id: tui
  content: 'aura-ui-terminal: Billing area, state, keys, renderer, goldens; desktop test'
  status: pending
  phase: 'Phase 5: page'
- id: docs
  content: docs/billing.md, the design-system entry and the harness changelog
  status: pending
  phase: 'Phase 6: docs and checks'
- id: checks
  content: fmt, clippy -D warnings, tests and the file-size check per project; ship and report
  status: pending
  phase: 'Phase 6: docs and checks'
---

# Profile app: Billing section

Add Profile › Billing to the terminal UI and the desktop (which paints the same cells): credits balance and usage, the current plan and billing period, credit history and payments from the old billing service, read through new authenticated pass-through routes on aura-gateway and drawn as a zui component, with deliberate loading, empty, signed-out and error states.

## Todos

- [ ] the old billing service: add status, period start and price to /v1/subscriptions/me, with a test and a changelog, in its own commit
- [ ] aura-gateway: authenticated /v1/billing/* pass-through routes, with tests, docs/api.md and a changelog
- [ ] aura-ui billing views, UiEvent/UiCommand::Billing, aura-config gateway_url()
- [ ] aura-app event_loop/billing: client, wire, map, handler, with tests
- [ ] aura-ui-widgets Billing zui component (props, view, style, tests)
- [ ] aura-ui-terminal: Billing area, state, keys, renderer, goldens; desktop test
- [ ] docs/billing.md, the design-system entry and the harness changelog
- [ ] fmt, clippy -D warnings, tests and the file-size check per project; ship and report

<!-- end of generated header: edit below -->

## How it works today

The Profile app lives in `repos/aura-harness/crates/ui/aura-ui-terminal/src/app/profile/`. It has three areas (Overview, Plans, Activity), each built as `PageRow`s from state the UI already holds; nothing is fetched for it. The desktop embeds the same terminal `App` and paints its cells, so a Profile area built in the terminal UI shows in the window too.

The app reaches one authenticated backend: aura-gateway, at `AURA_GATEWAY_URL` (default `https://aura-router.onrender.com`, read in `aura-model`'s `AnthropicConfig::from_env`), signing in with the session's zOS access token (`state.agent_loop.config_mut().auth_token`, which also carries an `AURA_GATEWAY_JWT`). The gateway talks to the old billing service only with its service key (`OLD_BILLING_URL`, `OLD_BILLING_API_KEY`) to check and debit credits. It has no route a user can read their billing through.

the old billing service's user endpoints take the same user JWT: `GET /v1/accounts/me` (balance, lifetime purchased, granted and used, plan, auto-refill; creates the account on first read), `GET /v1/subscriptions/me` (plan, `is_subscribed`, monthly credits, period end), `GET /v1/credits/transactions?limit&offset` (newest first, `has_more`) and `GET /v1/payments?limit` (Stripe payments). The release feed already shows the session-side pattern (`UiEvent::ReleaseFeed` and `UiCommand::ReleaseFeed`, answered from a spawned task in `aura-app/src/event_loop/release_feed/`). The Dev app (branch `aura/dev-app-release-feed-features-2-rus568`, not landed yet) shows the UI pattern: a zui component in `aura-ui-widgets/src/components/release_feed/` (`mod.rs`, `view.rs`, `style.rs`, `tests.rs`) laid out at the page width and painted into the cells by `renderer/zui_form.rs` (`lay_out`, `paint_body`).

## Decisions

- **Data path: the gateway, as pass-through reads.** The gateway gets `GET /v1/billing/account`, `/v1/billing/subscription`, `/v1/billing/transactions` and `/v1/billing/payments`. Each requires `AuthUser` (the JWT is validated first), forwards the caller's bearer token to the matching the old billing service user endpoint with a 10 s timeout, and passes the old billing service's status and JSON body through. Only `limit` and `offset` are forwarded, parsed as numbers and capped. the old billing service unreachable is `503 BILLING_UNAVAILABLE`. Authorization stays in the old billing service; no new direct connection from the app. The later subscribe and cancel todo adds `POST` routes beside these.
- **One small the old billing service change, in its own commit.** `GET /v1/subscriptions/me` gains three optional fields: `status` (`active`, `cancelled`, `past_due`), `current_period_start` and `monthly_price_cents`. It is additive, so existing callers are unaffected. Without them the page could not show the period's start, a subscription that ends at period end, or a past-due one, which the cancel todo needs.
- **Usage.** The page shows the balance, usage this period (summed from the loaded `usage` transactions since the period start, shown only when the loaded page reaches back that far), and lifetime used, granted and purchased. One credit is one cent, so `12,345 credits` reads with `$123.45` beside it.
- **Placement.** Billing is Profile's third area, between Plans and Activity.
- **Drawn as a zui component, as the Dev app is.** A `Billing` component in `aura-ui-widgets` takes display-ready strings from the host, uses zui-kit's `ListHeading` for its section headings and `billing-*` rules over zui tokens for everything else, and has a reserved, empty actions row under the plan card for subscribing and cancelling.
- **Payments fail on their own.** Stripe not configured, or no Stripe customer, does not fail the page: no customer reads as no payments, and any other failure is a muted note in the Payments section.
- **When it loads.** It loads on entering Billing when nothing is loaded or the last load is over 60 s old, and again on `r`. A sign-in change clears it. An answer that arrives when the page is not loading is dropped.

## Phase 1: the old billing service (own commit)

In the old billing servicecrates/the old billing service-service/src/handlers/subscriptions.rs`, add `status`, `current_period_start` and `monthly_price_cents` to `SubscriptionStatusResponse`, filled in `status()` from `account.subscription` and `Plan::monthly_price_cents`. Add a test in `crates/the old billing service-service/tests/` (following its `common.rs` helpers) for an account with and without a subscription. If the old billing servicedocs/api.md` exists by then, document the fields there; otherwise document them on the struct. Add the old billing servicechangelog.d/profile-app-billing-section-rus611.md`. Commit this alone.

## Phase 2: aura-gateway

- Add `crates/server/src/handlers/billing.rs` (or a `billing/` folder with `tests.rs`) holding the four handlers and one shared `forward` helper (bearer token, whitelisted query, timeout, status and body passed through), and register the routes in `router.rs`.
- Test it with the stub the old billing service pattern from `handlers/proxy/tests/mod.rs` (an axum router on `127.0.0.1:0`), making `test_jwt` and `test_state` `pub(crate)` so the billing tests reuse them. Cover a 200 passed through with the token forwarded, a 401 without a token, the old billing service's 404 passed through, the query cap, and the old billing service down giving 503.
- Document the routes in `repos/aura-gateway/docs/api.md` and add `repos/aura-gateway/changelog.d/profile-app-billing-section-rus611.md`.

## Phase 3: shared types (aura-ui, aura-config)

- Add `crates/ui/aura-ui/src/events/views/billing.rs` with `BillingRequest::Load`, and `BillingUpdate::{Loaded(Box<BillingSnapshot>), SignedOut, Failed { message }}`. `BillingSnapshot` holds the credits, an optional `SubscriptionView` (plan, status, monthly credits and price, period start and end in ms), the transactions (`CreditTransactionView` with a `CreditKind` enum mapped from the old billing service's `transaction_type`, amount, balance after, description, time in ms), `transactions_more`, and `PaymentsView::{Listed(Vec<PaymentView>), Unavailable(String)}`.
- Wire `UiEvent::Billing` and `UiCommand::Billing`, and fix every exhaustive match that needs it.
- Add `gateway_url()` to `aura-config/src/gateway_env.rs` with the default URL, and use it in `aura-model`'s `AnthropicConfig::from_env` so both read one default.

## Phase 4: the session side (aura-app)

Add `crates/surface/aura-app/src/event_loop/billing/` with these parts:

- `mod.rs` holds `handle(state, request)`. It answers `SignedOut` without a token; otherwise it spawns the load and sends `UiCommand::Billing`. It is dispatched from `ui_events/places.rs`, with its domain in `ui_events/mod.rs`.
- `client.rs` holds the reqwest calls to the gateway with a timeout. The account loads first, because it creates the billing account; the other three load together with `tokio::join!`. It turns 401 into "sign in again", 404 on the route into "this gateway does not serve billing yet", and 503 or no connection into "billing is unavailable right now".
- `wire.rs` holds the serde mirrors of the old billing service's JSON.
- `map.rs` maps wire to view: RFC 3339 to ms, the type string to `CreditKind`, unknown kinds kept as `Other`, and the usage this period.

Tests cover the mapping table-driven, plus the client against a local axum stub for loaded, signed out, 401, unreachable and payments unavailable.

## Phase 5: the page (aura-ui-widgets, aura-ui-terminal, aura-desktop)

- `aura-ui-widgets/src/components/billing/` holds `mod.rs` (`BillingProps { body, width }`, `BillingBody::{Loading, SignedOut, Failed(String), Loaded(BillingSummary)}`, keys), `view.rs`, `style.rs` and `tests.rs`. Its sections are Credits (balance, usage), Plan (name, status tag, period, monthly credits and price, then the empty reserved actions row), History (date, kind tag, description, signed amount in the success or muted colour, balance after) and Payments. The empty states are "No subscription: free plan, N credits each month", "No credit activity yet" and "No payments yet". Loading, signed out and failed are one deliberate line each, and failed says `r` tries again.
- `aura-ui-terminal/src/app/profile/billing/` holds the state on `App`: idle, loading, loaded with the time it loaded, failed, or signed out. It also holds the load policy and `UiCommand::Billing` handling (in `commands/mod.rs`), the mapping from `BillingSnapshot` to `BillingSummary` (credits with thousands separators, `Jun 15, 2025` dates, plan names such as `Mortal (free)`), and keys: `r` reloads in the list or the page; in the page, the arrows, Page Up/Down, Home and End scroll and Esc goes back. It also handles the wheel. `profile/mod.rs` adds `Billing` to `AREAS` and fixes the area indexes its tests use.
- `aura-ui-terminal/src/renderer/shell/billing.rs` draws the component in the page panel as `features.rs` does, with the scroll clamped. It is called from `render_page_panel` in `renderer/shell/mod.rs` when Profile's Billing area is in front.
- Tests: mapping and state tests in `app/profile/billing/tests.rs`; renderer goldens in `src/app/tests/golden/profile/` via `golden_tests::check_in` for loading, signed out, failed, empty (no history, no subscription), loaded, and loaded with payments unavailable; and an `aura-desktop` shell test that Profile › Billing shows the balance in the window.

## Phase 6: docs and checks

- Write `repos/aura-harness/docs/billing.md` covering the data path, the states, the load policy and the decisions above. It also says where subscribe and cancel go: the reserved actions row, new `BillingRequest` variants, and gateway `POST` routes.
- Add the `Billing` component entry to `docs/design-system.md`, and add `repos/aura-harness/changelog.d/profile-app-billing-section-rus611.md`.
- Run, per project from its folder: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (`--all-features` for the old billing service, as its README says), and the tests of the changed crates. Then run `bash repos/aura-harness/scripts/check_file_size.sh`, keeping every file under 500 lines and every function under 50. Run `cargo hakari generate && cargo hakari manage-deps` only if a dependency changed.
- Ship with `git_ship`, post a short summary in the channel, and report to COO2.

## What could go wrong

- The deployed gateway will 404 the new routes until it is redeployed. The page shows that as its own error message rather than a blank page.
- The Dev app branch also edits `render_page_panel`, `commands/mod.rs`, `components/mod.rs` and `design-system.md`. If the queue reports a conflict, merge main and keep both.
- The other member editing the old billing service may touch `subscriptions.rs`. The change stays additive and in its own commit so it merges cleanly.
