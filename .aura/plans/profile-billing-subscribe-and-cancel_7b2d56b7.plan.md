---
name: 'Profile Billing: subscribe and cancel'
overview: Add Subscribe (Pro, Crusader, Sage through Stripe Checkout), Manage (the Stripe portal) and Cancel (with an in-page confirmation) to Profile › Billing's reserved actions row, backed by three new aura-gateway POST routes that forward to z-billing with the user's own token. z-billing itself does not change.
created_at: 2026-12-06T09:19:33Z
author: 1acfe9f52b06e753bd4eb53f08435e0fc8829f8b1134e0bc63334a470a594815
model: claude/claude-opus-5-5
machine: aura-rus619-1acf
todos:
- id: branch
  content: git_start_task, merge RUS611's billing branch in
  status: pending
  phase: 'Phase 1: Setup'
- id: gateway
  content: Gateway POST checkout/portal/cancel routes, generic forward, tests, api.md
  status: pending
  phase: 'Phase 2: Gateway'
- id: ui-types
  content: 'aura-ui: PaidPlan, BillingAction, BillingRequest::Act, BillingUpdate::Action, ActionOutcome'
  status: pending
  phase: 'Phase 3: Shared types'
- id: session
  content: 'aura-app: client post/checkout/portal/cancel, actions.rs with opener and watch, LoopState abort handle, stub-gateway tests'
  status: pending
  phase: 'Phase 4: Session'
- id: widgets
  content: 'aura-ui-widgets Billing: PlanActions view, buttons, BillingMessage, tests'
  status: pending
  phase: 'Phase 5: Page'
- id: terminal
  content: 'aura-ui-terminal: action stage, keys, pointer spots, body wiring, tests and goldens'
  status: pending
  phase: 'Phase 5: Page'
- id: desktop
  content: 'aura-desktop dock test: subscribe pressed in the window'
  status: pending
  phase: 'Phase 5: Page'
- id: docs
  content: billing.md, design-system.md, gateway api.md, changelogs in both projects
  status: pending
  phase: 'Phase 6: Ship'
- id: checks
  content: fmt, clippy -D warnings, tests, file-size check for aura-harness and aura-gateway
  status: pending
  phase: 'Phase 6: Ship'
- id: ship
  content: Merge main (once RUS611 lands), git_ship, report when landed
  status: pending
  phase: 'Phase 6: Ship'
---

# Profile Billing: subscribe and cancel

Add Subscribe (Pro, Crusader, Sage through Stripe Checkout), Manage (the Stripe portal) and Cancel (with an in-page confirmation) to Profile › Billing's reserved actions row, backed by three new aura-gateway POST routes that forward to z-billing with the user's own token. z-billing itself does not change.

## Todos

- [ ] git_start_task, merge RUS611's billing branch in
- [ ] Gateway POST checkout/portal/cancel routes, generic forward, tests, api.md
- [ ] aura-ui: PaidPlan, BillingAction, BillingRequest::Act, BillingUpdate::Action, ActionOutcome
- [ ] aura-app: client post/checkout/portal/cancel, actions.rs with opener and watch, LoopState abort handle, stub-gateway tests
- [ ] aura-ui-widgets Billing: PlanActions view, buttons, BillingMessage, tests
- [ ] aura-ui-terminal: action stage, keys, pointer spots, body wiring, tests and goldens
- [ ] aura-desktop dock test: subscribe pressed in the window
- [ ] billing.md, design-system.md, gateway api.md, changelogs in both projects
- [ ] fmt, clippy -D warnings, tests, file-size check for aura-harness and aura-gateway
- [ ] Merge main (once RUS611 lands), git_ship, report when landed

<!-- end of generated header: edit below -->

## Where this starts

RUS611's Profile › Billing (`aura/profile-app-billing-section-rus611`, in the queue but not on main yet) reads billing through four gateway GET routes (`repos/aura-gateway/crates/server/src/handlers/billing/mod.rs`). It maps the answers in `aura-app/src/event_loop/billing/` and draws the widgets' zui `Billing` component (`aura-ui-widgets/src/components/billing/`) through `aura-ui-terminal/src/app/profile/billing/` and `renderer/shell/billing.rs`. The desktop paints the same `App`. Under the plan's facts the component has an empty row keyed `billing/plan/actions` (`actions_key`), and its `Message` is `()`. I start my branch from main with `git_start_task`, then merge RUS611's branch into it. Once that branch lands I merge main.

## What z-billing offers

From `repos/z-billing` (`handlers/subscriptions.rs`, `z-billing-core/src/account.rs`, `docs/api.md`):

| Plan | Price | Monthly credits | How to get it |
|------|-------|-----------------|---------------|
| Mortal | free | 2,500 | everyone without a subscription |
| Pro | $20 | 5,000 | `POST /v1/subscriptions/checkout {"plan":"pro"}` gives a Stripe Checkout `url` |
| Crusader | $60 | 12,000 | the same with `crusader` |
| Sage | $200 | 40,000 | the same with `sage` |

- Checkout refuses a user who already has a subscription, active or cancelling. For them, `POST /v1/subscriptions/portal` gives a Stripe Customer Portal `url`, where they can change plans, update the card or resume.
- `POST /api/subscriptions/cancel` (the zOS-compatible route) sets Stripe's `cancel_at_period_end`. The stored status becomes `cancelled` only when Stripe's `customer.subscription.updated` webhook arrives.
- zOS's `POST /api/subscriptions/zero-pro` charges a card inline, with no Stripe-hosted confirmation. It sells the same Pro price, so it is not exposed.

## Gateway: three POST routes

These go in `handlers/billing/`, next to the reads, with the same checks as the reads: `AuthUser`, the caller's own bearer token forwarded, z-billing's status and body passed back unchanged, a 10 s upstream timeout, and 503 `BILLING_UNAVAILABLE` when z-billing can't be reached.

- `POST /v1/billing/subscription/checkout` takes `{"plan": "pro" | "crusader" | "sage"}`. Any other plan is a 400 that never reaches z-billing. The gateway builds the body it sends to `/v1/subscriptions/checkout` itself, so nothing else from the caller is passed on.
- `POST /v1/billing/subscription/portal` forwards to `/v1/subscriptions/portal`.
- `POST /v1/billing/subscription/cancel` forwards to `/api/subscriptions/cancel`.

`forward` becomes generic over the method and an optional JSON body, so the reads keep working unchanged. Register the three routes in `router.rs` and document them in `repos/aura-gateway/docs/api.md`. Tests against the stub z-billing cover the path and token forwarded, the body built, the answer passed back, a bad plan refused without an upstream call, a missing token refused, and z-billing down giving 503. They go in a new file under the billing tests, so no file passes 500 lines.

## Shared types (aura-ui)

In `events/views/billing.rs`:

```rust
pub enum PaidPlan { Pro, Crusader, Sage }           // id(), name(), monthly_price_cents(), monthly_credits(), ALL
pub enum BillingAction { Subscribe(PaidPlan), Manage, Cancel }
pub enum BillingRequest { Load, Act(BillingAction) }
pub enum BillingUpdate { Loaded(..), SignedOut, Failed { message }, Action { action: BillingAction, outcome: ActionOutcome } }
pub enum ActionOutcome { Opened { url: String, opened: bool }, Done, NotYet, Failed(String) }
```

The prices and credits copy z-billing-core's constants, for display only. Stripe Checkout shows the price that is charged. Add the new types to the re-exports in `events/mod.rs`.

## Session side (aura-app `event_loop/billing/`)

- `client.rs`: split `get` into a shared request helper, and add `post` (JSON body optional) plus `checkout(plan)`, `portal()` and `cancel()` returning a URL or a `ReadError`. Each action gets its own message: z-billing's own 400 text, for example "You already have a subscription", is shown as it is.
- A new `actions.rs` answers `BillingRequest::Act` in a spawned task:
  - **Subscribe or Manage:** fetch the URL and accept only `https://` with no whitespace, quote or control characters. Open it with `aura_auth::open_browser`, which is injected so tests never launch a browser. Reply `Opened { url, opened }`.
  - **Watching for a subscription:** after Subscribe, poll `GET /v1/billing/subscription` every 5 s for up to 30 min. When a subscription exists, reply `Done`; on timeout, `NotYet`. Transient errors keep polling; an unauthorized token or a gateway without the route ends the watch as `Failed`.
  - **Cancel:** post the cancel, then poll every 2 s for up to 2 min until the status reads `cancelled` or the subscription is gone. Then reply `Done`, or `NotYet` if it never shows ("Stripe accepted it; it can take a minute to show").
  - **Manage:** no watch; the user presses `r` after changing things in the portal.
- `LoopState` gets one field holding the running watch's `AbortHandle`. A new action aborts the previous watch, so watches never pile up. The field is added in the three constructors (`event_loop/mod.rs`, `tests/fixture.rs`, `app_log/swarm.rs`).
- Tests use a stub gateway on `127.0.0.1:0` with millisecond watch settings and a recording opener. They cover: checkout opened then `Done` once the stub reports a subscription; a non-https URL refused; a 400 message passed through; cancel `Done` after the status flips, and `NotYet` when it never does; a 401 ending the watch; no token giving `SignedOut`.

## The page: widgets component

`components/billing/` gains `PlanActions` on `PlanCard`:

- `offers`: one row per paid plan for a free account. Each row has the name in the label column, the price, the credits muted, and a zui-kit `Button` labelled "Subscribe".
- `prompt`: the cancel question.
- `buttons`: one row of buttons.
- `status`: a toned line for pending, success or error text.
- `picked` and `hovered` indexes.

Buttons are numbered offers first, then the row, each keyed `action_key(i)` under `actions_key()`. The picked one is `selected` (accent), and the hovered one has `State::Hover` (the hover fill). A disabled one is faint. The free plan's note now sits above the offers. `Message` becomes `BillingMessage::Pressed(usize)`, sent from a `PointerDown` inside an enabled button's bounds, as `ReleaseFeed` does. The view stays in `view.rs`; a new `actions.rs` view file keeps both under 500 lines. Component tests cover the layout per state, the pressed index and disabled buttons.

```text
 PLAN
 Mortal (free)
 Monthly credits    2,500
 No subscription: free plan, 2,500 credits each month.
 Pro                $20 a month        5,000 credits    Subscribe
 Crusader           $60 a month       12,000 credits    Subscribe
 Sage               $200 a month      40,000 credits    Subscribe
 Finish subscribing to Pro in Stripe Checkout in your browser. This page updates once you have paid.
```

## The page: terminal app (and so the desktop)

A new `app/profile/billing/actions.rs` holds the action state on `BillingPage`: `picked`, plus a stage. Each stage, and what the row shows:

| Stage | Buttons | Line |
|-------|---------|------|
| Idle, free plan | Subscribe ×3 | none |
| Idle, active or past due | Manage in Stripe, Cancel plan | none |
| Idle, cancelled or unknown state | Manage in Stripe | none |
| Confirming cancel | Keep plan (picked first), Cancel plan | "Cancel your Pro plan? It stays on until Jul 15, 2025, then does not renew." |
| Pending | the same, all disabled | "Opening Stripe Checkout for Pro…", "Cancelling your plan…", "Opening the Stripe billing portal…" (muted) |
| Opened, checkout | Subscribe enabled, to pick another plan | finish in the browser, or "Open this link: <url>" when no browser opened |
| Opened, portal | Manage, Cancel | "The Stripe billing portal is open in your browser. Press r to reload after changes." |
| Done | per the reloaded plan | "You are subscribed to Pro." / "Your plan is cancelled; it stays on until the period ends." (success) |
| NotYet | per plan | the warning text, with "Press r to reload" |
| Failed | per plan | why (error tone) |

- An action update is taken only while the stage waits for that same action; anything else is dropped. `Done` reloads the page (`load_billing`). The existing `billing_update` load path is unchanged. A change of who is signed in resets the stage with the page.
- **Keys**, with the page focused: Left and Right (or `h` and `l`) move the pick. Enter or Space press it. While confirming, `y` cancels the plan, and `n` or Esc keep it. Up and Down still scroll, and `r` still reloads. Entering the page picks the first button.
- **Pointer:** `renderer/shell/billing.rs` returns each button's laid-out rect, clipped to the body, as the page spots (`areas.page`), as `features.rs` does. `click_shell` and the hover map `ShellHover::Row(i)` to the billing button `i` when Billing is in front, and a click focuses the page.
- `summary.rs` stays pure. The host adds the actions view (`App::billing_body`) from the snapshot's `SubscriptionView`, the stage and the focus.
- **Tests:** a new tests file covers the stage transitions, keys, confirm and decline, the dropped stale answers, the reload on `Done`, and which buttons each subscription state gets. New goldens in `src/app/tests/golden/profile/` cover free with offers, subscribed, confirming cancel, pending, opened checkout, done, and failed. Existing goldens are re-recorded with `AURA_UPDATE_GOLDENS=1` and the diffs checked.
- **Desktop:** a test in `aura-desktop/src/shell/tests/dock.rs` loads a free snapshot, presses into the page and Enter, checks that `asked()` holds the subscribe request, and checks that the window shows the pending line.

## Decisions (recorded in docs/billing.md)

- **Subscribing goes only through Stripe Checkout, and plan changes through the Stripe portal.** Both are opened in the browser, so the only thing that charges is the user confirming in Stripe. zOS's inline `zero-pro` route is not used.
- **Cancelling asks first, in the page.** It cancels at the end of the period, which charges nothing. It goes through z-billing's existing `/api/subscriptions/cancel`.
- **No z-billing change.** Instead of writing the cancelled status in z-billing, which would race RUS612's review and the webhook, the session watches the subscription until the webhook shows the change. Both actions use the same watch.
- **The page updates on its own after a change:** the session's watch sends `Done`, and the page reloads.
- **Plan prices in the app are a display copy** of z-billing-core's constants. Checkout shows the binding price.
- **The pick defaults to "Keep plan"** when confirming, so a stray Enter never cancels.
- **Links to open must be https**, and when no browser can be started the page shows the link.

## Docs, changelogs, checks

- Update `repos/aura-harness/docs/billing.md`: replace "Subscribing and cancelling (next)" with the flow, the states table and the decisions.
- Update `docs/design-system.md` (the `Billing` entry: the actions row, buttons, prompt and status line) and `repos/aura-gateway/docs/api.md`.
- Add changelog entries in `repos/aura-harness/changelog.d/` and `repos/aura-gateway/changelog.d/`, named after the branch.
- In both projects, run `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`. Run the tests of the changed crates (`aura-ui`, `aura-ui-widgets`, `aura-ui-terminal`, `aura-app`, `aura-desktop`, and the gateway server) and `bash repos/aura-harness/scripts/check_file_size.sh`. Then `git_ship`, and report once the queue lands it.
