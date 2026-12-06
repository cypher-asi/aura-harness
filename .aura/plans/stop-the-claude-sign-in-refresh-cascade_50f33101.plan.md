---
name: Stop the Claude sign-in refresh cascade
overview: One member's 401 makes the app throw away the current, still-valid Claude tokens of every account and refresh them. The refresh revokes the tokens the cloud machines still hold, so their calls fail, and each failure starts another refresh. The fix refreshes only a token that was really refused, sends every new token to the machines straight away, and lets held members carry on by themselves once a new token is in place.
created_at: 2026-12-05T01:18:09Z
author: aa288f19dbc5898f8f706db89a9d916f364a64f1b65ee55e394e1ac5ba9f29eb
model: claude/claude-opus-5-5
machine: aura-rus424-aa28
todos:
- id: precise-refusal
  content: Pass the refused bearer through CredentialResolver::refused and reject only that token's hash
  status: pending
- id: recheck
  content: Add SubscriptionProvider::token_works (Claude via profile) and AuthManager::recheck_access_tokens with single-flight and fresh-token grace
  status: pending
- id: hold-turn
  content: hold_turn spawns recheck + hub.sync_plans instead of reject_access_tokens
  status: pending
- id: push-renewals
  content: Renewal watch on AuthManager; cloud/plan_push.rs syncs plans on every renewal; SYNC_EVERY to 30s
  status: pending
- id: auto-resume
  content: 'credential_epoch + recover/renewal.rs: clear sign-in holds when the epoch changes, after a plan sync'
  status: pending
- id: tests
  content: Tests for refusal precision, recheck, renewal push, epoch-based resume, Claude token_works
  status: pending
- id: gates-ship
  content: fmt, clippy -D warnings, crate tests, file-size check, changelog fragment, git_ship
  status: pending
---

# Stop the Claude sign-in refresh cascade

One member's 401 makes the app throw away the current, still-valid Claude tokens of every account and refresh them. The refresh revokes the tokens the cloud machines still hold, so their calls fail, and each failure starts another refresh. The fix refreshes only a token that was really refused, sends every new token to the machines straight away, and lets held members carry on by themselves once a new token is in place.

## Todos

- [ ] Pass the refused bearer through CredentialResolver::refused and reject only that token's hash
- [ ] Add SubscriptionProvider::token_works (Claude via profile) and AuthManager::recheck_access_tokens with single-flight and fresh-token grace
- [ ] hold_turn spawns recheck + hub.sync_plans instead of reject_access_tokens
- [ ] Renewal watch on AuthManager; cloud/plan_push.rs syncs plans on every renewal; SYNC_EVERY to 30s
- [ ] credential_epoch + recover/renewal.rs: clear sign-in holds when the epoch changes, after a plan sync
- [ ] Tests for refusal precision, recheck, renewal push, epoch-based resume, Claude token_works
- [ ] fmt, clippy -D warnings, crate tests, file-size check, changelog fragment, git_ship

<!-- end of generated header: edit below -->

## What the evidence shows

This cloud machine's node log (`/var/log/aura/node.log`, 01:07:22) shows **both** Claude accounts (`1@fact0ry.com` and `m@zode.org`) answering `401 "OAuth access token has been revoked."` within 150 ms, on the first sampling step of a turn. These are two separate grants. Revoking both at the same moment is not a random event on Anthropic's side: it fits a process that refreshed every account at once. The wording "revoked", rather than "expired", fits a token that was replaced by a refresh, because a Claude refresh rotates the grant and drops the access token it replaces.

The code explains how that happens and why it keeps happening:

- `recover/mod.rs` `hold_turn` calls `state.auth.reject_access_tokens()` on any member's 401, local or cloud. It does not know which token was refused.
- `AuthManager::reject_link_token` (`aura-auth/src/manager/credentials.rs` around line 243) marks the token **in the vault now**, not the refused one. It does this for **every** Claude and ChatGPT account. A cloud machine that failed on an old token therefore makes the app throw away the new, valid token. The plan pool's `CredentialResolver::refused(account)` has the same flaw for local calls.
- The next use refreshes each marked account. That refresh revokes the token boxd still holds for every cloud machine. Refreshes made in the app process (on a local model call) are not pushed to boxd. `PlanSync` only notices them on its next tick, and `SYNC_EVERY` is 120 s.
- During that window every busy cloud member gets a 401, is held, and calls `reject_access_tokens` again, which starts another refresh. This explains 11 of 15 held at once. Local members read the vault on every call and get the new token, which explains why a few kept working. Many refreshes in quick succession can also end in a refused refresh (`ReauthRequired`), and that is when the user has to sign in again.
- Resuming: sign-in holds clear only when a model call works, the user signs in, or a 15-minute probe runs for one member at a time (`recover/state.rs`). When every member is held, nothing makes a working call, so they mostly wait for a manual retry.

The cross-process file lock (`manager/refresh_lock.rs`) does stop two processes from spending one refresh token, so refresh-token reuse is ruled out. The cascade above is the cause. Nothing is needed from the user beyond one fresh sign-in if a link is already marked for re-authentication.

## Fix 1: refuse exactly the token that was refused

- Change `CredentialResolver::refused(&self, account)` in `aura-core-auth/src/traits.rs` to `refused(&self, account: &str, bearer: &str)`. In `aura-model/src/plan_pool/mod.rs`, keep the bearer that signed the call, before `sign` consumes the credential, and pass it on a 401. Update the test resolvers in `plan_pool/tests.rs` and `plan_models/tests.rs`.
- In `AuthManager`, `refused` and `reject_link_token` store the hash of the **refused bearer**. `is_rejected` already compares hashes, so a vault that already holds a newer token is no longer refreshed.

## Fix 2: check before refreshing when the refused token is unknown

Cloud machines never see the real token: boxd fills it in. So the app cannot know which bearer a cloud machine sent.

- Replace the blind `reject_access_tokens()` with `async fn recheck_access_tokens(&self)`. It goes in a new `manager/recheck.rs` so `credentials.rs` stays under 500 lines.
- For each plan link of the user, it asks the provider whether the current token still works. Add a new `SubscriptionProvider::token_works(&tokens) -> Option<bool>` with a default of `None`. Claude implements it with the profile GET that `plan_tier` already uses: 200 means `Some(true)`, 401 means `Some(false)`, and anything else means `None`.
- Only `Some(false)` marks the token as rejected. With `None` (no check available, or no answer), a token issued less than 10 minutes ago is kept, since the machine most likely sent the old one, and an older token is rejected, as before.
- Rechecks run one at a time. A recheck within 60 s of the last one is skipped, so 11 holds cost one check.
- `hold_turn` spawns the recheck and then `hub.sync_plans(owner)` (a no-op without a hub) instead of calling `reject_access_tokens()`. `refused_token` stays as it is. Update `reject_access_token` and `reject_access_tokens` and their tests to the new behaviour, or remove them if nothing else uses them.

## Fix 3: every new token reaches the machines at once

- `AuthManager` gets a renewal counter on a `tokio::sync::watch` channel. It is bumped in `keep_grant` (any refresh) and when a link is added, and exposed as `renewals()`.
- A new file `aura-app/src/event_loop/cloud/plan_push.rs` (`cloud/mod.rs` is at 500 lines) spawns a task when the hub is set up, next to `set_plan_credentials`. On each change it calls `hub.sync_plans(&auth.owner())`. It holds a `Weak` to the hub and ends when the hub is gone.
- Lower `SYNC_EVERY` in `aura-engine-cloud/src/plans.rs` from 120 s to 30 s, so a refresh made by another aura process reaches the machines sooner. It only rotates a secret when the token changed, and it makes network calls only when a refresh is due.

## Fix 4: held members carry on by themselves

- Add `AuthManager::credential_epoch(&Owner) -> u64`. It hashes each plan link's id, `expires_at` and status from the index. That data is not secret, is read fresh on every call, and changes whenever any process refreshes or signs in.
- Keep the renewal tracking in a new small `recover/renewal.rs`, since `state.rs` is at 479 lines. `hold_turn` notes the epoch of each sign-in pause. In `tick`, when the current epoch differs from the noted one, the app awaits `hub.sync_plans` and then clears the sign-in holds through a new `Recovery::credentials_renewed()`. That clears sign-in holds only, not plan limits. The existing cooldown still applies.

## Tests

- In `aura-auth/src/manager/tests/refresh_across_processes.rs`, or a new `tests/refused.rs` module:
  - A refusal of an old bearer, after another manager refreshed, does not refresh again. The fake counts refreshes and should show 1.
  - A refusal of the current bearer refreshes once.
  - `recheck_access_tokens` with a fake whose `token_works` is `Some(true)` makes no refresh. With `Some(false)` it refreshes once. With `None` and a fresh token it makes no refresh.
  - The renewal counter moves on a refresh.
  - `credential_epoch` changes on a refresh made by a second manager over the same vault.
- In `plan_pool/tests.rs`: a 401 passes the bearer that was sent.
- In `aura-auth-claude` provider tests: `token_works` maps 200 to true and 401 to false against the loopback fixture.
- In `aura-app` recovery tests (`tests/held_members.rs` or `tests/recovery.rs`): a held sign-in member resumes after the epoch changes, with no sign-in and no working model call, and stays held while the epoch is unchanged.
- In `aura-engine-cloud`: keep the `plans/tests.rs` tests passing with the new `SYNC_EVERY`.

## Shipping

Run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, the tests of `aura-auth`, `aura-auth-claude`, `aura-model`, `aura-engine-cloud` and `aura-app`, and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`. Add `repos/aura-harness/changelog.d/<branch suffix>.md`, then `git_ship`.
