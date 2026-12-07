---
name: z-billing review and hardening
overview: Fix the credit and payment races, remove the test-auth bypass and the RocksDB backend so plain `cargo test` builds and runs every test, bring repos/z-billing to the repo's conventions (50-line functions, tests/it, no unwrap, timeouts), test PgStore against a real Postgres, and add `.env.example` and `docs/api.md`.
created_at: 2026-12-06T08:19:49Z
author: 4d96e1f4f3d5854351e87d831d845825e7ebdb263d91b884d9bb8a1f74fa00fa
model: claude/claude-opus-5-5
machine: aura-rus612-4d96
todos:
- id: store-core
  content: 'Rewrite z-billing-store: async Store trait, credit guards, webhook claims, migration 0005, PgStore split with timeouts, MemoryStore, drop RocksDB'
  status: pending
  phase: 'Phase 1: Store'
- id: store-tests
  content: 'Store tests/it: conformance suite on MemoryStore and live PgStore (schema per test, skip without URL), checked against a local docker Postgres'
  status: pending
  phase: 'Phase 1: Store'
- id: core-rates
  content: 'z-billing-core: rate cards as const tables, split long functions, pricing tests green'
  status: pending
  phase: 'Phase 1: Store'
- id: service-async
  content: 'Service: await the store, use credit guards, webhook claims, broadcast helper, refill guard, remove test-auth and RocksDB config'
  status: pending
  phase: 'Phase 2: Service'
- id: service-security
  content: 'Service: Stripe tolerance, Lago hex/base64 and dedupe key, constant-time keys, redacted config Debug, outbound timeouts, input validation'
  status: pending
  phase: 'Phase 2: Service'
- id: lints
  content: Add clippy.toml (50 lines), unwrap/expect lints, remove too_many_lines allows, split long functions, drop default-members
  status: pending
  phase: 'Phase 2: Service'
- id: service-tests
  content: Move service integration tests to tests/it with MemoryStore and signed tokens; add auth, webhook and concurrency tests
  status: pending
  phase: 'Phase 3: Tests and docs'
- id: docs
  content: Add .env.example, docs/api.md, dev-postgres compose, README and spec updates, monorepo 10.7b note, changelog fragment
  status: pending
  phase: 'Phase 3: Tests and docs'
- id: ship-main
  content: Run fmt, clippy -D warnings, cargo test and the file-size check for repos/z-billing; git_ship the main entry
  status: pending
  phase: 'Phase 4: Ship'
- id: ship-queue
  content: 'Second branch: queue-check Postgres for z-billing, drop --all-features, CI workflow Postgres service; ship'
  status: pending
  phase: 'Phase 4: Ship'
---

# z-billing review and hardening

Fix the credit and payment races, remove the test-auth bypass and the RocksDB backend so plain `cargo test` builds and runs every test, bring repos/z-billing to the repo's conventions (50-line functions, tests/it, no unwrap, timeouts), test PgStore against a real Postgres, and add `.env.example` and `docs/api.md`.

## Todos

- [ ] Rewrite z-billing-store: async Store trait, credit guards, webhook claims, migration 0005, PgStore split with timeouts, MemoryStore, drop RocksDB
- [ ] Store tests/it: conformance suite on MemoryStore and live PgStore (schema per test, skip without URL), checked against a local docker Postgres
- [ ] z-billing-core: rate cards as const tables, split long functions, pricing tests green
- [ ] Service: await the store, use credit guards, webhook claims, broadcast helper, refill guard, remove test-auth and RocksDB config
- [ ] Service: Stripe tolerance, Lago hex/base64 and dedupe key, constant-time keys, redacted config Debug, outbound timeouts, input validation
- [ ] Add clippy.toml (50 lines), unwrap/expect lints, remove too_many_lines allows, split long functions, drop default-members
- [ ] Move service integration tests to tests/it with MemoryStore and signed tokens; add auth, webhook and concurrency tests
- [ ] Add .env.example, docs/api.md, dev-postgres compose, README and spec updates, monorepo 10.7b note, changelog fragment
- [ ] Run fmt, clippy -D warnings, cargo test and the file-size check for repos/z-billing; git_ship the main entry
- [ ] Second branch: queue-check Postgres for z-billing, drop --all-features, CI workflow Postgres service; ship

<!-- end of generated header: edit below -->

## What the review found

z-billing works, but its credit paths aren't safe under concurrency, and the gateway calls it concurrently on every model call. These are the findings that matter, roughly in order of impact:

- **Lost debits, which mean free usage.** Grants run `add_credits`, then `get_account`, then `put_account(&updated)` to set a grant timestamp. `PgStore::put_account` upserts every column, `balance_cents` included, so a usage debit that lands between the read and the write gets overwritten. This happens in `credits/grants.rs` (signup, daily and monthly grants), in `credits/referral.rs`, and in `invoice.paid` and the Lago subscription start in `webhooks/`.
- **Double grants.** The daily and monthly grants run lazily inside `POST /v1/usage/check` and `GET /v1/credits/balance`, and they check the timestamp before they act. Parallel model calls at the turn of the day can each grant once. The referral bonus has the same problem: Stripe sends `customer.subscription.created` and `.updated` almost together, and both pass the `has_referral_bonus` check.
- **Double credit from a webhook.** Stripe and Lago webhooks are deduplicated with "has event, handle it, then record it", so a concurrent retry of the same event credits twice.
- **Multiple card charges.** Every usage event that leaves the balance under the threshold spawns an auto-refill, and each one charges the card off-session until credits arrive.
- **Usage idempotency.** `process_usage` checks `usage_events` before it takes the row lock, so a concurrent duplicate fails with a 500 (a unique violation) instead of `duplicate_event`. The PK prevents a double debit.
- **Accounting.** `add_credits` adds every grant to `lifetime_purchased_cents`, so `lifetime_granted_cents` stays at 0.
- **Blocking the runtime.** `PgStore` wraps every query in `block_in_place` plus `block_on` behind a sync `Store` trait. This breaks rule 6.1, and it panics on a current-thread runtime. The pool has no acquire or statement timeout.
- **Webhook checks.** Stripe signatures have no timestamp tolerance, so a captured request can be replayed. The Lago check only takes a hex HMAC, but Lago sends base64. A Lago event without a `lago_id` dedupes under the key `unknown`, so after the first one, every later event like it is dropped.
- **Auth and secrets.** API keys are compared with `!=`, which leaks timing. `ServiceConfig` derives `Debug` with every secret in it. The zos sync, Mixpanel and Anthropic cost calls have no timeout.
- **Input.** `amount_usd: NaN` passes the purchase checks. `event_id` can be empty. Deleting an account that has transactions gives a 500 (a foreign-key violation).
- **Conventions.**
  - The `test-auth` bypass is a cargo feature.
  - The integration tests need the `test-auth` and `rocksdb-backend` features, so plain `cargo test` fails.
  - The tests are spread over five test binaries.
  - About 27 functions run past 50 lines, 7 of them with `too_many_lines` allows.
  - `crypto.rs` has an `expect`.
  - There's no `clippy.toml`.
  - Nothing tests `PgStore` against a real database.

## Decisions

- **The RocksDB backend is removed.** Production runs on Postgres; the default build already requires `DATABASE_URL`. RocksDB had no locking around its compound writes, it needs clang and a C++ build, and it was the only reason the tests needed a feature. The new `MemoryStore` (in `z-billing-store`, always compiled) backs the tests. The service still refuses to start without `DATABASE_URL`, as the default build does today. `DATA_DIR` is dropped.
- **The `test-auth` feature is deleted, not hidden.** The tests sign real HS256 tokens with a test `AUTH_COOKIE_SECRET` and the zOS kid, so they exercise the production auth path. No build can reach a bypass.
- **The `Store` trait becomes async** (`async-trait`), and every handler awaits it.
- **`put_account` never touches money.** On an existing row it updates only the profile fields: subscription, auto-refill, Lago and Stripe ids, `is_zero_pro`, `referred_by` and `updated_at`. Balances, lifetime counters and grant stamps change only through `credit` and `process_usage`.
- **Webhook claims.** A webhook is claimed before it's handled (`INSERT ... ON CONFLICT`), completed on success, and released on error so Stripe's retry works. A claim older than 10 minutes and never completed (the process crashed) can be taken again. Migration `0005` adds `processed_webhooks.completed_at` and backfills it for existing rows.
- **Auto-refill** is guarded per user in the process (a set of refills in flight in `AppState`) and re-reads the balance before it charges. With several instances, two could still both charge; that's left for a decision (below).
- **Lifetime counters.** Purchases and auto-refills count as purchased; every other credit counts as granted. The rows already stored keep their old numbers.
- **The Postgres test** reads `Z_BILLING_TEST_DATABASE_URL`, else `AURA_DB_TEST_URL` (the URL the merge queue's throwaway Postgres exports). It never reads `DATABASE_URL`, which may point at production. Each test makes its own schema, migrates it and drops it. Without a URL the test prints `skipped` and passes, as aura-db's live test does.
- **The queue and CI changes ship as a second, small entry.** `.aura/queue-check.sh` is a file every project builds with, so an entry that changes it runs every project's checks. Keeping it separate keeps the main entry's checks to z-billing.

## How the store changes

`z-billing-store` keeps `Store`, `PgStore` and the migrations, adds `MemoryStore`, and drops `rocks`, `keys`, `schema`, `rocksdb` and `ciborium`. The trait's account and transaction methods keep their meaning. `update_balance` is removed (it was deprecated and unused). These are the new or changed methods:

```rust
async fn create_account(&self, account: &Account) -> Result<bool>;      // insert if absent
async fn get_or_create_account(&self, user_id: &UserId) -> Result<Account>;
async fn credit(&self, request: &CreditRequest) -> Result<Option<i64>>;  // None: guard said no
async fn process_usage(&self, event: &UsageEvent, tx: &CreditTransaction) -> Result<i64>;
async fn claim_webhook_event(&self, event_id: &str, source: &str) -> Result<bool>;
async fn complete_webhook_event(&self, event_id: &str) -> Result<()>;
async fn release_webhook_event(&self, event_id: &str) -> Result<()>;

pub enum CreditGuard { Always, SignupOnce, DailyOnce { day_start }, MonthlyAfter { cutoff }, MonthlyRenewal, ReferralOnce }
```

`credit` runs in one transaction. It locks the account row, checks the guard, adds `amount_cents` (which must be positive) to the balance and the right lifetime counter, sets the guard's stamp, and inserts the ledger row with the real `balance_after_cents`. `add_credits` stays as a provided wrapper over `CreditGuard::Always`.

`process_usage` inserts the usage event with `ON CONFLICT DO NOTHING` first, and a duplicate becomes `DuplicateEvent`. It rejects a negative cost, then locks the row, checks the balance and debits it.

`StoreError` keeps its variants and adds `InvalidAmount` and `HasHistory` (delete refused). `Database` carries the operation and the `sqlx::Error` source instead of a bare string.

`PgStore::connect(url)` builds the pool with a 10 s acquire timeout and a 30 s `statement_timeout`, and `PgStore::migrate()` holds the `sqlx::migrate!` call, so the service drops its direct `sqlx` dependency. `postgres/` is split into `accounts.rs`, `ledger.rs`, `webhooks.rs` and `rows.rs`, each function under 50 lines.

## How the service changes

- **Handlers** await the store, and every get-or-create goes through `get_or_create_account`.
  - Signup, daily and monthly grants, referral, `invoice.paid` and Lago's subscription start call `credit` with their guard.
  - The inviter's referral bonus is granted only when the invitee's `ReferralOnce` credit went through.
  - A shared `AppState::broadcast_balance` replaces the eight copies of the JSON broadcast.
- **Webhooks** follow claim, handle, then complete, or release on error. Stripe verification takes `now` and rejects a timestamp more than 300 s old. The Lago check accepts a hex or base64 HMAC, and its dedupe key falls back to a SHA-256 of the body.
- **Auth.** The bypass and the `test-auth` feature are gone. `SELF_SIGNED_KID` is public so tests can sign tokens. API keys are compared in constant time.
- **Config.** `Debug` redacts secrets. The RocksDB fields are dropped, and `main` fails fast without `DATABASE_URL`.
- **Timeouts.** Every outbound request has one, including zos, Mixpanel and Anthropic.
- **Validation.** `amount_usd` must be finite. `event_id` must be 1 to 256 characters. Deleting an account with history gives 409 `conflict`.
- **Lints.** The workspace adds `unwrap_used`, `expect_used` and `too_many_lines`, with a `clippy.toml` at 50 lines that allows unwrap and expect in tests. Every `too_many_lines` allow is removed and the long functions are split into named steps. The rate cards in `z-billing-core` become `const` tables read by one insert function, in the same order, so later entries still override earlier ones.
- **The workspace.** `default-members` is dropped from `Cargo.toml`, so `cargo test` at the root runs every crate.

## Tests

- The service's five integration binaries become `crates/z-billing-service/tests/it/`: `main.rs`, plus `common`, `accounts`, `credits`, `health`, `usage/`, `lago/`, `stripe/`, `live_api/`, and new `auth` and `webhooks` modules. The Stripe, Lago and live tests keep their `#[ignore]` or skip-without-secrets behaviour.
- `TestHarness` uses `MemoryStore` and signed HS256 tokens. The new tests:
  - `Bearer test-token:<uuid>` gets 401.
  - A signed Stripe checkout event delivered twice, and concurrently, credits once.
  - A stale Stripe timestamp is rejected.
  - Concurrent `/v1/usage/check` calls grant the daily credit once.
- `crates/z-billing-store/tests/it/` holds a conformance suite written against `&dyn Store`, run on `MemoryStore` always and on `PgStore` when a URL is set. It covers:
  - Serialization round-trips.
  - `put_account` leaving the balance alone.
  - Duplicate usage events.
  - Insufficient credits rolling back.
  - Each guard granting once under 20 concurrent tries.
  - Concurrent debits never going below zero, with no lost debits.
  - Webhook claim, complete, release and stale reclaim.

## Docs

- `repos/z-billing/.env.example` lists every variable the code reads, secrets left blank.
- `repos/z-billing/docs/api.md` documents each route: auth, request, response and error codes, with the error envelope `{error:{code,message,details}}`. It has a "Changes in this review" section for the Profile app's Billing work.
- The README drops the RocksDB, `test-auth` and `--all-features` notes and says how to run the Postgres test with `docker compose` (a compose file like aura-db's `dev-postgres`).
- The `test-token` lines in `docs/spec/v0.1.0/08-authentication.md` are replaced.
- Section 10.7b of `docs/monorepo.md` records the outcome.
- The changelog fragment goes in `repos/z-billing/changelog.d/`.

## API compatibility

The routes and the request and response JSON stay the same. These are the behaviour changes, each listed in `docs/api.md`:

- A concurrent duplicate usage event returns 409 `duplicate_event`, not 500.
- Deleting an account that has history returns 409.
- A Stripe webhook older than 5 minutes gets 400.
- `lifetime_granted_cents` now counts grants.
- `"Bearer test-token:..."` never authenticates.

## The second entry: queue and CI

This entry starts after the first lands.

- `.aura/queue-check.sh` drops `--all-features` for z-billing and starts the throwaway Postgres for a z-billing test check (`needs_postgres`).
- The note lines in `.aura/queue-postgres.sh` stop saying "aura-db" only.
- `.github/ci-workflows/z-billing.yml` gets a `postgres:17` service with `Z_BILLING_TEST_DATABASE_URL`, plain `cargo clippy` and `cargo test` without `--all-features`, and no clang.

## Left for a decision

- Auto-refill is guarded only within one process. With more than one instance, it needs a database claim or a Stripe idempotency key.
- The CORS default `*` mirrors any origin with credentials. It's harmless with bearer tokens, but should be an allow-list in production.
- Concurrent `put_account` profile updates (a webhook and a user editing settings) can still overwrite each other's profile field. No money moves.
- The Render service still deploys from `cypher-asi/z-billing`. If its build passes `--features rocksdb-backend`, that flag has to go when Render moves to this repo.
