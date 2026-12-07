### Profile shows your billing

##### Added

- Profile has a Billing area, between Plans and Activity, in the
  terminal UI and the desktop app. It shows your credits (balance, what
  you used this period or the last 30 days, and lifetime used, granted
  and bought, with dollars beside them), your plan and its billing
  period (status, renewal or end date, monthly credits and price), your
  credit history and your card payments. It reads z-billing through the
  gateway's new `/v1/billing/*` routes with your zOS sign-in, loads when
  you open it (again after a minute) and on `r`, and says plainly when
  it is loading, when you are signed out, when billing can't be read
  (and that `r` tries again), and when you have no subscription,
  history or payments yet. See `docs/billing.md`.
