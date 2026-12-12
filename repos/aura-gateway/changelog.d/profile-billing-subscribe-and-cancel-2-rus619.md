### Signed-in users can subscribe, manage and cancel their plan

##### Added

- `POST /v1/billing/subscription/checkout` (`{"plan": "pro" | "crusader"
  | "sage"}`), `/v1/billing/subscription/portal` and
  `/v1/billing/subscription/cancel`: a Stripe Checkout URL for a paid
  plan, the Stripe Customer Portal URL, and cancelling at the end of the
  period, from zpay with the caller's own token and passed through
  unchanged (`docs/api.md`, Billing). A plan zpay does not sell is
  `400` without a call to zpay. The Aura Profile app's Billing
  section uses them.
