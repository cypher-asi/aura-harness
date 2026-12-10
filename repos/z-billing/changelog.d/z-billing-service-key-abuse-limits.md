### z-billing: limits on what a stolen service key can do

##### Fixed

- `/v1/credits/referral-grant` pays only against the invitee's signup
  record: its account must exist, have had its signup grant, and name the
  inviter in `referred_by`. Before, any pair of user IDs was paid, so a
  key holder could mint credits for one inviter without end.
- An account receives at most `REFERRAL_INVITER_CAP` (default 20)
  referral bonuses, its own included, on the grant route and the
  first-subscription path alike; the cap is checked under the account's
  row lock, so parallel grants can't pass it. Invitees still get theirs.
- A usage event's cost, sent as `cost_cents` or priced from its tokens,
  must be at most `MAX_USAGE_COST_CENTS` (default 5000, $50), or the
  event gets 400 and nothing is debited.

##### Added

- `SERVICE_API_KEYS`: one key per service (`service:scopes=key`, scopes
  `usage` and `grants`). A request with one acts as its service whatever
  `X-Service-Name` says, and gets 403 outside its scopes. The shared
  `SERVICE_API_KEY` still works and warns at startup.
