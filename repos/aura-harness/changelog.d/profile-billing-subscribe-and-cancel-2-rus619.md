### Subscribe, manage and cancel your plan from Profile › Billing

##### Added

- Profile › Billing, in the terminal UI and the desktop app, lets you
  change your plan. On the free plan each paid plan (Pro $20, Crusader
  $60, Sage $200 a month) has a Subscribe button that opens Stripe
  Checkout in your browser; the page says what is under way and updates
  on its own once you have paid. A subscriber gets Manage in Stripe (the
  Stripe billing portal, to change plans or the card) and Cancel plan,
  which asks first, with Keep plan picked, and ends the plan with its
  period. Nothing is charged without your confirming in Stripe. The
  buttons take Left and Right, Enter or Space, and the pointer; while
  cancelling asks, `y` cancels and `n` or Esc keep the plan. When no
  browser can be opened the page shows the link. Failures say why, in
  z-billing's own words where it gave them. See `docs/billing.md`.
