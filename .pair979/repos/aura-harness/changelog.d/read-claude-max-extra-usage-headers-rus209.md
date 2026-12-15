### Claude Max extra usage no longer reads as a spent weekly limit

##### Fixed

- A 429 from a Claude plan whose account runs on Max extra usage
  (`anthropic-ratelimit-unified-overage-status: allowed` or
  `allowed_warning`) is retried as a normal rate limit, with its own
  `retry-after` and within the usual retry budget. Before, a refused
  weekly window stopped the agent for days ("Claude plan limit reached
  (weekly window); it resets in 2d 7h.") although extra-usage credits
  were left.
- When extra usage refused the call too (`overage-status: rejected`),
  the stop says why, from `-overage-disabled-reason`: "Claude plan limit
  reached (weekly window); out of extra-usage credits; it resets in 3d
  4h.", or "extra usage is off". It resets at the window's reset or at
  `-overage-reset`, whichever comes first.

##### Changed

- Failed model calls log every `anthropic-ratelimit-unified-*` header at
  debug, and again at warn when a limit stops the call, so a stop can be
  told from a throttle afterwards.
- `aura_model::LimitReached` has a new field `extra_usage`
  (`ExtraUsageRefusal`: `Off`, `OutOfCredits`, `Refused`).
