### z-billing: one charge per auto-refill, validated CORS, race-free settings

##### Fixed

- Auto-refill charges the card at most once per refill across
  instances: the refill is claimed under the account's row lock, the
  charge carries a Stripe `Idempotency-Key` per refill, an unknown
  outcome keeps its key for the retry, and a paid refill is credited
  once (migration `0006_auto_refill_claims.sql`).
- Concurrent settings edits (a webhook and a user change, say) no longer
  undo each other: handlers edit through `Store::edit_account`, which
  applies the change under the row lock and writes only the profile
  fields.
- `CORS_ORIGINS` entries with a trailing `/` now match; entries that
  aren't origins are ignored with a startup warning instead of silently.

##### Changed

- A missing `CORS_ORIGINS` still allows any origin, but the service warns
  at startup; `.env.example` no longer sets it to `*`.
- `z_billing_store::testing::TestDb` (doc-hidden) gives the service's
  tests the store's schema-per-test Postgres.
