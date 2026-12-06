### Subscription status reports its status, period start and price

##### Added

- `GET /v1/subscriptions/me` also returns `status` (`active`, `cancelled`
  until the period ends, `past_due`) and `current_period_start` when the
  account has a subscription, and `monthly_price_cents` always (0 for the
  free tier). The fields are additive; existing callers are unaffected.
  The Aura Profile app's Billing section reads them through aura-gateway.
