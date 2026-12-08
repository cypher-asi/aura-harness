---
name: Sign-in key refresh reaches live cloud machines
overview: Make a renewed Claude or ChatGPT token reach every running cloud member, idle or mid-turn, on its next model call without replacing the machine. The hub re-sends routes to every awake machine whenever a plan secret changes. The node drops its pooled model connections on new routes and retries a refused call once on a fresh connection.
created_at: 2026-12-06T05:29:35Z
author: 7f3bd39dc46de954a2a53c4fc06d468fcc964283d35fedddeb246260b520a1cc
model: claude/claude-opus-5-5
machine: aura-rus595-7f3b
todos:
- id: trait
  content: Add routes_generation/swapped_in_transit to CredentialResolver and drop_connections to ModelProvider
  status: pending
- id: model
  content: 'aura-model: ClientSlot for Anthropic and ChatGPT providers, PlanPool fresh-connection retry and generation check, with tests'
  status: pending
- id: node
  content: 'aura-node: PlanResolver bumps generation on set and reports swapped_in_transit, with tests'
  status: pending
- id: hub
  content: 'aura-engine-cloud: tick returns changed owners, resend_plans_if_awake, hub/plan_push.rs renew_routes, maintain loop, with tests'
  status: pending
- id: app
  content: 'aura-app: coordinator window counts only coordinator fixes; resync report wording; tests'
  status: pending
- id: docs
  content: Update docs/configuration.md and add the changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy, crate tests, file-size check, then git_ship
  status: pending
---

# Sign-in key refresh reaches live cloud machines

Make a renewed Claude or ChatGPT token reach every running cloud member, idle or mid-turn, on its next model call without replacing the machine. The hub re-sends routes to every awake machine whenever a plan secret changes. The node drops its pooled model connections on new routes and retries a refused call once on a fresh connection.

## Todos

- [ ] Add routes_generation/swapped_in_transit to CredentialResolver and drop_connections to ModelProvider
- [ ] aura-model: ClientSlot for Anthropic and ChatGPT providers, PlanPool fresh-connection retry and generation check, with tests
- [ ] aura-node: PlanResolver bumps generation on set and reports swapped_in_transit, with tests
- [ ] aura-engine-cloud: tick returns changed owners, resend_plans_if_awake, hub/plan_push.rs renew_routes, maintain loop, with tests
- [ ] aura-app: coordinator window counts only coordinator fixes; resync report wording; tests
- [ ] Update docs/configuration.md and add the changelog.d entry
- [ ] fmt, clippy, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## What is broken today

The hub does put the right token into boxd, so the stale token is not on the hub side. `refresh_sign_in` asked Claude and got "works" for both accounts, then `PlanSync::force_sync` set every secret again. The automatic path does the same: on every renewal, `AuthManager::renewals` calls `CloudHub::sync_plans`, which rotates any secret whose value changed. A machine never holds the token, only a `bxds_` placeholder. boxd's transparent egress proxy (its CA is `boxd-egress.crt`) swaps the real value in on the way to `api.anthropic.com`.

The old token is held between that boxd secret and the node's request:

- **The node keeps one connection open.** On this machine the node held a single keep-alive TLS connection to `api.anthropic.com` across every model call of a turn (the same local port from one call to the next). `AnthropicProvider` and `OpenAiResponsesProvider` build one `reqwest::Client` each, with `tcp_keepalive(30s)` and the default 90-second idle pool. A busy member therefore never opens a new connection. If boxd's proxy resolves the secret when a connection opens, or only reloads a machine's secrets on a new exec session (its `UpdateMachineSpec` docs say secrets "reach new shells and exec sessions"), the node keeps sending the revoked value. That explains every symptom: both accounts' calls share that connection, the canary resumes about 25 s later on the same pooled connection, and only a new node process (a machine replacement or a node update) cleared it.
- **Only idle machines get routes again.** `CloudHub::resync_plans` re-sends routes only through `VmFleet::resend_plans_if_idle`, so a machine with a turn running gets nothing. The automatic push (`sync_plans`) only sets the boxd secret and never touches the machine at all.
- **The rate limit counts the user's fixes too.** `SignInDesk::begin` records `last` for every fix, including the one the user's `/login` starts (`Asker::User`). So a coordinator's `refresh_sign_in` right after a sign-in answered "fixed less than 2 minutes ago", even though that fix had not helped.

No timer fights the manual refresh. The 30 s `PlanSync::tick` (with its half-life early refresh) and the sign-in checks refresh under the same per-link locks, and each refresh does revoke the token before it. That only hurt because the new value never reached busy connections. A `/login` on the user's computer keeps the link id (`linking.rs` reuses the existing id) and stores new tokens; in the hub process it bumps `renewals`, and from another process the 30 s tick picks it up. Either way the push then has to reach the machines, which is the part that fails.

## Node side: new routes and refusals use a fresh connection

- In `aura-core-auth/src/traits.rs`, add two default methods to `CredentialResolver`. `routes_generation(&self) -> u64` returns 0 by default and moves whenever the resolver's routes are replaced. `swapped_in_transit(&self) -> bool` returns false by default and is true when bearers are placeholders that a proxy swaps.
- In `aura-model`, add a default no-op `ModelProvider::drop_connections(&self)` in `lib.rs`. Add a small `fresh_client.rs` module with `ClientSlot`, which holds a builder closure and the current `reqwest::Client` behind a `RwLock`. `get()` clones the current client; `renew()` builds a new one, and on a build failure keeps the old one and logs a warning. `AnthropicProvider` (both clients, used in `anthropic/provider/client/headers.rs`) and `OpenAiResponsesProvider` hold `ClientSlot`s and implement `drop_connections` with `renew()`. Requests already in flight keep their clone of the old client and finish normally.
- In `PlanPool`, add a new `plan_pool/fresh.rs` to keep `mod.rs` under 500 lines. It does two things:
  - Before each call, if `resolver.routes_generation()` moved since the last call, it calls `inner.drop_connections()`.
  - When an account answers 401 and `resolver.swapped_in_transit()` is true, it drops the connections and retries that account once before moving to the next. The local hub never retries, because its resolver says false.
- In `aura-node/src/cloud_node/plans.rs`, `PlanResolver::set` bumps an `AtomicU64` generation on every claim, and `swapped_in_transit` returns true. A re-sent claim therefore makes the member's next model call open a new connection, even mid-turn.

## Hub side: every token change reaches every awake machine

- `PlanSync::set` reports whether it wrote, `sync_owner` reports whether any slot changed, and `PlanSync::tick` returns the owners whose secrets changed. If `plans.rs` goes over 500 lines, move `PlanStatus` and `status()` into `plans/status.rs`.
- Add `VmFleet::resend_plans_if_awake` in `fleet/routes.rs`. It works like `resend_plans_if_idle` but also takes Busy machines (state Ready or Busy, node claimed), and it still skips a machine whose claim gate is held, since that claim sends the current routes anyway. A re-claim mid-turn is safe: it carries the same node and mesh tokens, `apply_claim` only swaps routes, and the git files are written atomically. Replace `resend_plans_if_idle` with it.
- Move `sync_plans` and `resync_plans` out of `hub/state.rs` into a new `hub/plan_push.rs`, which shares one `renew_routes(owner)`. That function sets each of the owner's placed agents' templates, marks them unsent, and re-sends them to every awake machine, `RESYNC_AT_ONCE` at a time. `sync_plans` calls it when the tick changed that owner's secrets. `resync_plans` always calls it, busy machines included. The `maintain` loop in `hub/lifecycle.rs` calls a new `CloudHub::sync_all_plans()`, so a token another aura process refreshed also reaches running machines. The re-claim is a fresh boxd exec session that re-reads the placeholders, so it also covers boxd reloading secrets per session.

## Coordinator and user flow

- In `coordinator_view/sign_in.rs`, `SignInDesk::begin` records `last` only for a limited (coordinator) fix, so the user's `/login` fix no longer blocks the coordinator's `refresh_sign_in`.
- In `recover/resync.rs`, the report says how many awake machines got their routes now, "at work or idle", instead of "idle one(s)". The tool description in `sign_in.rs` changes the same way.

## Tests

- `aura-model` `fresh_client.rs`: a localhost `TcpListener` answering keep-alive HTTP/1.1 counts accepted connections. Two requests use one connection; after `renew()` the next request opens a second.
- `aura-model` `plan_pool/fresh_tests.rs`: with `swapped_in_transit`, a 401 followed by success on the same account drops connections once and serves from that account without a switch notice. Without it, the call moves on with no drop and no retry. A moved `routes_generation` drops connections once before the next call, and an unchanged one does not.
- `aura-node` `cloud_node/tests.rs`: `PlanResolver::set` moves `routes_generation` on every claim, including identical routes, and `swapped_in_transit` is true.
- `aura-engine-cloud` `plans/tests.rs`: `tick` returns only owners whose value changed.
- `aura-engine-cloud` `hub/tests/plan_routes.rs` (using `keep_claims`, `begin_work`):
  - A token change on `sync_plans` re-sends routes to a busy machine.
  - An unchanged token sends nothing.
  - `resync_plans` counts a busy machine in `sent_now`.
- `aura-app` `sign_in.rs`: a user fix doesn't start the coordinator's window, and a coordinator's still does.

## Docs, checks, ship

Update the rotation paragraph in `repos/aura-harness/docs/configuration.md`: a changed token re-sends routes to every awake machine, and a node opens a fresh connection on new routes or a refused call. Add `repos/aura-harness/changelog.d/sign-in-key-refresh-on-live-cloud-machin-rus595.md`, or name it after the branch `git_start_task` makes if the current one is not fresh. Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`, then `cargo test` for `aura-model`, `aura-node`, `aura-engine-cloud`, `aura-auth` and `aura-app`, then `bash scripts/check_file_size.sh`. Run all of them from `repos/aura-harness`. Then `git_ship`.

## What it takes to apply

The user must restart their local hub (desktop app) once this is on main. The busy-machine push, the forced re-send and the rate-limit change all live in the hub. Running machines need no manual step. The node half (fresh connections) arrives through the existing automatic node update at each member's next turn start, once the hub runs the new build. Until a machine is updated, the hub's re-claim still gives it a new exec session and fresh placeholders.

## Risk

I could not see boxd's proxy internals, so the fix covers both explanations: stale connections and per-session reloads. If a machine is still refused after this, the remaining cause is boxd's own delivery. The node's retry on a fresh connection and the hub's re-claim would then not help, and that would be a boxd bug to report.
