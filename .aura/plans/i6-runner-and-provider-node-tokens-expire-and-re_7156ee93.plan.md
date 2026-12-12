---
name: 'I6: runner and provider node tokens expire and renew'
overview: Give the merge queue runner's and the build provider's claims the 24 h expiry agents already have, and keep the app's runner link working across every re-claim by sharing a renewable token between the fleet and the link's node client.
created_at: 2026-12-12T07:59:33Z
author: 7d4379c60672e6a883f7d6bcb83ecd6622638a7dc07ae92961e0c8b9e908d5be
model: claude/claude-opus-5-5
machine: aura-rus874-7d43
todos:
- id: token
  content: Add fleet::NodeToken and make NodeClient hold it, with the one-time 401 resend
  status: pending
- id: claims
  content: 'Machine claim registry in VmFleet: 24h expiry, in-place token swap, renew_machine_claims on the maintenance tick'
  status: pending
- id: wire
  content: RunnerClaim/StartedRunner use the shared token; fix callers and tests
  status: pending
- id: tests
  content: Tests for expiry, renewal, re-claim and the 401 resend
  status: pending
- id: docs
  content: Update docs/cloud-isolation.md I6, module docs, changelog; run fmt/clippy/tests; ship
  status: pending
---

# I6: runner and provider node tokens expire and renew

Give the merge queue runner's and the build provider's claims the 24 h expiry agents already have, and keep the app's runner link working across every re-claim by sharing a renewable token between the fleet and the link's node client.

## Todos

- [ ] Add fleet::NodeToken and make NodeClient hold it, with the one-time 401 resend
- [ ] Machine claim registry in VmFleet: 24h expiry, in-place token swap, renew_machine_claims on the maintenance tick
- [ ] RunnerClaim/StartedRunner use the shared token; fix callers and tests
- [ ] Tests for expiry, renewal, re-claim and the 401 resend
- [ ] Update docs/cloud-isolation.md I6, module docs, changelog; run fmt/clippy/tests; ship

<!-- end of generated header: edit below -->

## Where things stand

RUS855's q1581 made claims carry a role and an expiry, and nodes refuse other roles' routes and expired tokens. Agent claims last 24 h and the fleet re-claims them after 20 h. `VmFleet::claim_machine` (runner and provider) still sends `expires_in_secs: None`, because the app's `RunnerLink` holds a `NodeClient` with the token by value: a re-claim would leave it calling with a dead token.

## Design

- **A renewable token.** New `fleet::NodeToken`: a shared cell holding the current `BoxdToken` plus an async "renewing" lock. `NodeClient` holds a `NodeToken` instead of a `BoxdToken` (`NodeClient::new` still takes a plain token; `NodeClient::renewable` takes a shared one).
- **The fleet keeps machine claims.** `VmFleet` gets a `machine_claims` map keyed by machine name: the machine, its git claim, its role, its `NodeToken` and when it was claimed. `claim_machine` goes through the machine's claim gate, holds the token's renewing lock while the claim runs, and on success swaps the new token into the existing cell. Every client made from it (the runner link's) follows at once. Claims now carry `expires_in_secs = NODE_TOKEN_LIFE` (24 h) for runner and provider.
- **Renewal before expiry.** `VmFleet::renew_machine_claims` re-claims each machine claim older than `RECLAIM_AFTER` (20 h) whose machine boxd lists running, with its stored git claim and role. A sleeping machine is skipped, since its next wake claims it. A gone one is forgotten. It runs on the hub's 30 s maintenance tick beside `reclaim_stale`.
- **No 401 window.** `NodeClient::read` resends a call once when the node answers 401: it waits for any renewal in progress to finish and retries only if the token changed since it was sent. A call that raced the claim therefore lands with the new token instead of failing a poll or a push.
- The runner's live socket checks the token only when it opens; it reopens with the current token.

## Tests

- Fleet: runner and provider claims carry their role and a day's life; a re-claim updates the token a client already holds; renewal re-claims only stale, running machines, skips sleeping ones, forgets gone ones.
- Node client: a call refused with 401 during a renewal is resent once with the new token; a 401 with an unchanged token isn't resent.
- Node: existing expiry tests stay.

## Docs

Update `docs/cloud-isolation.md` §10 I6 (drop "Not yet", describe renewal and the 401 resend) and the module doc in `fleet/machine_claim.rs`; add a changelog entry.
