### z-billing review: race-free credits, no test bypass, plain `cargo test`

##### Fixed

- Grants (signup, daily, monthly, referral, renewal) can no longer
  overwrite a usage debit made at the same time, or pay out twice under
  concurrent requests: each is one guarded store credit under the
  account's row lock, and saving an account never changes its balance.
- A webhook delivered twice, even at once, is handled once (claimed
  before handling, released on failure). Stripe deliveries older than
  five minutes are refused as replays; Lago's base64 signatures are
  accepted and events without a `lago_id` no longer collide.
- A concurrent duplicate usage event gives 409 `duplicate_event`, not
  500; deleting an account with history gives 409, not 500.
- Auto-refill charges once at a time per user and re-checks the balance
  before charging; `lifetime_granted_cents` counts grants.
- API keys are compared in constant time, the config's `Debug` redacts
  secrets, and every outbound call has a timeout. The Postgres store no
  longer blocks the async runtime and sets connection and statement
  timeouts.

##### Changed

- The `test-auth` login bypass and the RocksDB backend are gone; tests
  run on an in-memory store with real signed tokens, so plain
  `cargo test` builds and runs everything. The service needs
  `DATABASE_URL`.
- `clippy.toml` sets the 50-line function limit, with no
  `too_many_lines` allows left; integration tests live in `tests/it/`.

##### Added

- `.env.example`, `docs/api.md` (with the list of behaviour changes),
  `dev-postgres/compose.yaml`, and tests of `PgStore` against a real
  Postgres (`Z_BILLING_TEST_DATABASE_URL`, else `AURA_DB_TEST_URL`).
