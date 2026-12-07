### Signed-in users can read their own billing

##### Added

- `GET /v1/billing/account`, `/v1/billing/subscription`,
  `/v1/billing/transactions` and `/v1/billing/payments`: a signed-in
  user's balance, plan and billing period, credit history and payments,
  read from z-billing with the caller's own token and passed through
  unchanged (`docs/api.md`, Billing). z-billing unreachable is
  `503 BILLING_UNAVAILABLE`. The Aura Profile app's Billing section reads
  them.
