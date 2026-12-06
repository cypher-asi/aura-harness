---
name: 'z-billing: cross-instance refill claim, configurable CORS, race-free settings edits'
overview: Close the three issues RUS612 left in repos/z-billing. Auto-refill charges at most once per refill across instances, using a database claim and a Stripe idempotency key. CORS origins get a validated setting with a startup warning when it is missing. Account settings are edited under the row lock, so concurrent edits keep each other's changes. Routes and response shapes don't change.
created_at: 2026-12-06T09:24:22Z
author: 6cc022697007b3961edf20eb48d9c39ec52b523c6874f0b304bacec74b5e141c
model: claude/claude-opus-5-5
machine: aura-rus621-6cc0
todos:
- id: start
  content: git_start_task z-billing-refill-cors-settings-races
  status: pending
  phase: Setup
- id: pg-local
  content: Start dev-postgres and export Z_BILLING_TEST_DATABASE_URL
  status: pending
  phase: Setup
- id: testdb
  content: Move TestDb into a doc(hidden) z_billing_store::testing module; adapt store tests
  status: pending
  phase: Store
- id: edit-account
  content: Add Store::edit_account (memory + Postgres) with parallel conformance test
  status: pending
  phase: Store
- id: refill-store
  content: Add migration 0006, refill.rs rules, claim/finish_auto_refill in both stores, conformance tests
  status: pending
  phase: Store
- id: stripe-client
  content: StripeClient base_url, Api status, may_have_charged, Idempotency-Key on refill payment
  status: pending
  phase: Service
- id: auto-refill
  content: Move auto-refill to handlers/usage/auto_refill with claim/charge/finish and wiremock tests on memory+PG
  status: pending
  phase: Service
- id: handlers-edit
  content: Switch settings handlers to edit_account; add tests/it/settings_races.rs on memory+PG
  status: pending
  phase: Service
- id: cors
  content: CorsOrigins setting, startup warnings, routes layer, tests/it/cors.rs
  status: pending
  phase: Service
- id: docs
  content: Update docs/api.md, README, .env.example and changelog fragment
  status: pending
  phase: Docs
- id: checks
  content: fmt, clippy -D warnings, file-size check, cargo test with Postgres
  status: pending
  phase: Ship
- id: ship
  content: git_ship and report once it lands
  status: pending
  phase: Ship
---

# z-billing: cross-instance refill claim, configurable CORS, race-free settings edits

Close the three issues RUS612 left in repos/z-billing. Auto-refill charges at most once per refill across instances, using a database claim and a Stripe idempotency key. CORS origins get a validated setting with a startup warning when it is missing. Account settings are edited under the row lock, so concurrent edits keep each other's changes. Routes and response shapes don't change.

## Todos

- [ ] git_start_task z-billing-refill-cors-settings-races
- [ ] Start dev-postgres and export Z_BILLING_TEST_DATABASE_URL
- [ ] Move TestDb into a doc(hidden) z_billing_store::testing module; adapt store tests
- [ ] Add Store::edit_account (memory + Postgres) with parallel conformance test
- [ ] Add migration 0006, refill.rs rules, claim/finish_auto_refill in both stores, conformance tests
- [ ] StripeClient base_url, Api status, may_have_charged, Idempotency-Key on refill payment
- [ ] Move auto-refill to handlers/usage/auto_refill with claim/charge/finish and wiremock tests on memory+PG
- [ ] Switch settings handlers to edit_account; add tests/it/settings_races.rs on memory+PG
- [ ] CorsOrigins setting, startup warnings, routes layer, tests/it/cors.rs
- [ ] Update docs/api.md, README, .env.example and changelog fragment
- [ ] fmt, clippy -D warnings, file-size check, cargo test with Postgres
- [ ] git_ship and report once it lands

<!-- end of generated header: edit below -->

## Where things stand

RUS612's review left three open items, listed in `docs/monorepo.md` under "Left for a decision":

- **Auto-refill.** `handlers/usage/side_effects.rs` guards a refill with `AppState::refills_in_flight`, which is a per-process `HashSet`. Two instances that both see a low balance each run `trigger_auto_refill`, and each one charges `create_auto_refill_payment`, which sends no idempotency key.
- **CORS.** `CORS_ORIGINS` already exists (`config/mod.rs`, `routes.rs::build_cors_layer`). When it is unset it falls back to `*`, which mirrors any origin with credentials and logs nothing. Entries that don't parse are dropped silently, and an entry with a trailing slash (`https://app.zero.tech/`) can never match the `Origin` a browser sends.
- **Settings races.** Every settings write is a read, a change and then `Store::put_account`, which writes back all profile fields. Two writers can interleave (a subscription webhook and `POST /v1/credits/auto-refill`, say), and the later write then undoes the earlier one's field. `put_account` already leaves the balance alone.

## Fix 1: one charge per refill across instances

The refill state moves into the database. Migration `0006_auto_refill_claims.sql` adds two columns to `accounts`: `auto_refill_seq BIGINT NOT NULL DEFAULT 0`, which numbers the account's refills, and `auto_refill_claimed_at TIMESTAMPTZ`. The core `Account` type doesn't change. `AccountRow` reads columns by name, so the extra columns are harmless.

A new store module `z-billing-store/src/refill.rs` holds the shared rules, in the same style as `guard.rs`:

- `RefillClaim { user_id, seq, amount_cents, stripe_customer_id }`. Its `idempotency_key()` returns `z-billing-auto-refill-{user_id}-{seq}`.
- `RefillOutcome`, with three cases. `Paid(CreditTransaction)` means Stripe charged. `Declined` means Stripe answered and charged nothing. `Unknown` means a timeout, a 5xx or a 409, so the charge may have happened.
- `AUTO_REFILL_CLAIM_TTL` is 10 minutes, like the webhook claims.
- A pure function decides whether a refill is due. It is due when the setting is enabled, the balance is below the trigger, the account has a Stripe customer, and no claim younger than the TTL exists. It gets table-driven unit tests.

Two new `Store` methods, implemented in both `MemoryStore` and `PgStore` (a new `postgres/refills.rs`, which reuses `ledger.rs`'s `apply_credit` and `insert_ledger_row`, made `pub(super)`):

- `claim_auto_refill(user_id, now) -> Option<RefillClaim>` locks the row (`FOR UPDATE`), checks that a refill is due, and stamps `auto_refill_claimed_at`. When several callers race, exactly one gets the claim.
- `finish_auto_refill(claim, outcome) -> Option<i64>` locks the row. If `auto_refill_seq` no longer equals `claim.seq`, the refill was already finished and nothing is written. Otherwise:
  - `Paid` credits the account and writes the ledger row, advances the seq and clears the claim, all in one transaction.
  - `Declined` advances the seq and clears the claim.
  - `Unknown` clears the claim but keeps the seq.

This has two consequences. First, a later attempt at an `Unknown` refill, or a takeover after a crash, sends the same idempotency key. Stripe then replays its first answer instead of charging again, and that payment is credited exactly once. Second, a declined card gets a fresh key next time, so Stripe doesn't replay the decline.

Changes in the service:

- `StripeError::Api` gains `status: u16`, and a new `StripeError::may_have_charged()` returns true for transport errors, 5xx, 409 and 429.
- `StripeClient` gets a `base_url` field instead of the `BASE_URL` const, plus a `#[doc(hidden)] with_base_url` constructor so tests can point it at wiremock. `create_auto_refill_payment` takes the idempotency key and sends it as the `Idempotency-Key` header.
- The auto-refill code moves from `side_effects.rs` into `handlers/usage/auto_refill/mod.rs`. The flow is: claim the refill, charge with the key, retry once with the same key if the first try may have charged, then finish the refill. `refills_in_flight` stays as a cheap first filter that saves database round-trips during a burst, and its doc no longer claims it is the guarantee.

## Fix 2: CORS origins

`ServiceConfig::cors_origins` becomes a `CorsOrigins` enum in a new `config/cors.rs`, with three variants:

- `Unset` is today's behaviour: any origin is mirrored, with credentials. It is also the `Default`.
- `Any` is an explicit `*`.
- `List(Vec<HeaderValue>)` holds the configured origins.

`CorsOrigins::parse(Option<&str>)` trims each entry, strips a trailing `/` and skips empty entries. It refuses entries that aren't `http(s)://host[:port]`. `warnings()` returns the startup messages: the setting is missing, it is `*`, an entry was ignored, or the list ended up empty. `main.rs` logs each of them with `tracing::warn!`. `routes.rs::build_cors_layer` reads the enum and keeps its headers and methods exactly as they are.

The docs change in three places. `.env.example` replaces `CORS_ORIGINS=*` with a commented example and explains the missing case. The README table entry is updated, and `docs/api.md` gets a CORS paragraph.

## Fix 3: race-free settings edits

I chose to run each edit under the row lock rather than add a version check. Handlers only set fields, so a lock needs no retry loops and no new column. A new store method does this:

```rust
async fn edit_account(
    &self,
    user_id: &UserId,
    edit: &(dyn Fn(&mut Account) + Send + Sync),
) -> Result<Account>;
```

In Postgres it runs one transaction: `SELECT * ... FOR UPDATE`, then the edit, then an `UPDATE` of the profile columns and `updated_at` only. The balance, the counters, the grant stamps and the refill columns are never written. `MemoryStore` reuses `update_profile` under its lock. Without an account the method returns `NotFound`.

The handlers that write settings switch from get, change and `put_account` to `edit_account`. Each edit reads the fresh row, so a field derived from its old value (`subscription_from_stripe(data, current)`) is computed under the lock:

- `credits/payments.rs::configure_auto_refill`. It keeps its 404 "Account not found".
- `credits/grants.rs::record_signup_profile`.
- `webhooks/stripe_checkout.rs::link_subscription_customer`.
- `webhooks/stripe_subscriptions.rs`: `handle_subscription_update`, `handle_subscription_deleted` and `handle_payment_failed`.
- `subscriptions.rs::zos_customer_id`, which becomes `get_or_create_account` plus an edit. This is a one-line area. RUS619 is also working in this file, on subscribe and cancel, so the edit stays minimal.

`put_account` stays for inserts and test setup. Its doc now says handlers edit through `edit_account`.

## Tests

Each fix gets a test that fails without it:

- **Store conformance, on memory and on real Postgres.** A new `tests/it/conformance/refills.rs` checks four things:
  - 20 parallel claims produce one winner.
  - A paid refill is credited once, even with two finishers using the same seq.
  - A declined refill moves to a new key, and an unknown one keeps its key.
  - A stale claim can be taken again.

  `accounts.rs` gains a test where 20 parallel `edit_account` calls each add 1 to `auto_refill.trigger_below_cents` while credits run alongside. The result must be +20 with the balance exact. Both new tests join the `conformance_tests!` list.
- **The Postgres test setup.** `TestDb` moves from `z-billing-store/tests/it/live.rs` into a `#[doc(hidden)] pub mod testing` of the store crate, returning `Result` instead of `expect`, so the service tests can use the same schema-per-test setup.
- **Service refill tests** in `auto_refill/tests.rs`, run on `MemoryStore` and on `TestDb` when a URL is set, with Stripe served by wiremock:
  - Two `AppState`s on one store act as two instances and run 10 refills in parallel. Wiremock must see exactly one charge, with one ledger row.
  - A 500 followed by a success must give two requests with the same `Idempotency-Key` and one credit.
  - A 402 decline must lead to a different key on the next refill.
- **Service settings race** in a new `tests/it/settings_races.rs`, run on memory and Postgres. For 20 users at once it sends `POST /v1/credits/auto-refill`, a signed `customer.subscription.updated` webhook and a `signup-grant` with `is_zero_pro` in parallel over real HTTP. Each account must end with all three changes. During the build I'll check that it fails with the old handlers.
- **CORS.** Unit tests cover `parse` and `warnings`. A new `tests/it/cors.rs` checks that an unset setting mirrors any origin, that a listed origin (configured with a trailing slash) is allowed, and that an unlisted origin gets no `Access-Control-Allow-Origin`.

The Postgres runs use `Z_BILLING_TEST_DATABASE_URL` locally, from `dev-postgres/compose.yaml` started with docker.

## Docs, checks and shipping

`docs/api.md` gets a "Changes after the review" list covering:

- the refill claim, its key and its TTL;
- the `Unknown` versus `Declined` rule;
- the CORS setting;
- `edit_account`.

The stale "Left for a decision" pointer in `side_effects.rs` goes away. I'm leaving `docs/monorepo.md` as it is, since it sits outside `repos/z-billing`. The changelog fragment is `repos/z-billing/changelog.d/z-billing-refill-cors-settings-races-rus621.md`.

These checks must pass in `repos/z-billing`: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash ../aura-harness/scripts/check_file_size.sh` and `cargo test`, with the Postgres URL set. Then I ship with `git_ship`.

## What could go wrong

- **A payment that is never credited.** This can happen if Stripe charged, the outcome was `Unknown`, and the next refill for the same seq only comes after Stripe's 24-hour key window. The payment then stays visible in Stripe but uncredited, and I'll document this case. It is no worse than today.
- **A merge conflict with RUS619.** `subscriptions.rs` and `stripe/client/subscriptions.rs` (`Self::BASE_URL` becomes `self.base_url`) may conflict with RUS619's change. If they do, I'll resolve it on this branch and ship again.
- **Size limits.** `memory/mod.rs` is at 300 lines. The refill logic goes into a `memory/refill.rs` helper so every file stays under 500 lines and every function under 50.
