### aura-billing: z-billing joins the monorepo

##### Added

- z-billing, the credit billing service (accounts, plans and
  subscriptions through Stripe, credits, usage pricing and Lago), now
  lives in `repos/aura-billing/` with its full history. Its crate and
  binary names (`z-billing-*`, `z-billing-service`) are unchanged.

##### Changed

- The code passes the monorepo's gates: rustfmt, clippy with
  `-D warnings`, the 500-line file limit (long files split into modules,
  code moved, not rewritten) and its tests, run with `--all-features`.
- Three usage tests expect the long-context price a 1M-token request now
  gets, instead of the price from before long-context pricing.
