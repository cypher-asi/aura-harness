---
name: Desktop signs in with zID through zauth (option B)
overview: Replace the zOS sign-in with zID through zauth (email and password over OPAQUE, refreshed and revoked) as the desktop app's only sign-in and only bearer, keying plans and cloud ownership by the zID identity, with no migration of zOS records. Notes sync is left alone and gets no token.
created_at: 2026-12-10T02:30:42Z
author: 11df984d62641b43ed7517ba5d2f4e347aa7d826aed0bc698c6b3d5c730ae508
machine: local
todos:
- id: core-types
  content: Replace StoredSession with ZidSession and rename ProviderKind/Owner Zos to Zid in aura-core-auth
  status: pending
  phase: 'Phase 1: zauth client'
- id: zid-crate
  content: Add crates/auth/aura-auth-zid (OPAQUE login, refresh, revoke) with stub-zauth tests; delete aura-auth-zos; hakari
  status: pending
  phase: 'Phase 1: zauth client'
- id: vault-manager
  content: Vault zID slot, lenient index, forget zOS slot; AuthManager login/logout/zid_access_token with cross-process lock and tests
  status: pending
  phase: 'Phase 2: aura-auth'
- id: rename-sweep
  content: Mechanical Zos to Zid rename across model, gate, cloud, tests so the workspace compiles
  status: pending
  phase: 'Phase 3: callers'
- id: app-wiring
  content: 'aura-app: auth events, async SignIn for uploads, phone link token, keeper task and sweep sync, cloud, db_shadow, notes token removed, billing text'
  status: pending
  phase: 'Phase 3: callers'
- id: ui-cli
  content: UI ZidAccountView, profile, /login and /logout zid, desktop fixtures, CLI login/logout/whoami/move
  status: pending
  phase: 'Phase 3: callers'
- id: e2e-docs
  content: E2E suite to zID; README Signing in section, docs, changelog entry
  status: pending
  phase: 'Phase 3: callers'
- id: live-check
  content: Live check on production zauth with a throwaway identity against api.aura.ai, then revoke its sessions
  status: pending
  phase: Finish
- id: ship
  content: fmt, clippy, tests, file-size check, then git_ship
  status: pending
  phase: Finish
---

# Desktop signs in with zID through zauth (option B)

Replace the zOS sign-in with zID through zauth (email and password over OPAQUE, refreshed and revoked) as the desktop app's only sign-in and only bearer, keying plans and cloud ownership by the zID identity, with no migration of zOS records. Notes sync is left alone and gets no token.

## Todos

- [ ] Replace StoredSession with ZidSession and rename ProviderKind/Owner Zos to Zid in aura-core-auth
- [ ] Add crates/auth/aura-auth-zid (OPAQUE login, refresh, revoke) with stub-zauth tests; delete aura-auth-zos; hakari
- [ ] Vault zID slot, lenient index, forget zOS slot; AuthManager login/logout/zid_access_token with cross-process lock and tests
- [ ] Mechanical Zos to Zid rename across model, gate, cloud, tests so the workspace compiles
- [ ] aura-app: auth events, async SignIn for uploads, phone link token, keeper task and sweep sync, cloud, db_shadow, notes token removed, billing text
- [ ] UI ZidAccountView, profile, /login and /logout zid, desktop fixtures, CLI login/logout/whoami/move
- [ ] E2E suite to zID; README Signing in section, docs, changelog entry
- [ ] Live check on production zauth with a throwaway identity against api.aura.ai, then revoke its sessions
- [ ] fmt, clippy, tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## Where things stand

The desktop app signs in to zOS (`crates/auth/aura-auth-zos`, `zosapi.zero.tech`). The session (`aura_core_auth::StoredSession`) sits in the vault (keyring `aura/credentials`, fallback `~/.aura/credentials.json`). `Identity::Zos` and `Owner::Zos { user_id }` key linked plans and cloud ownership, and the access token goes out as the bearer everywhere: to aura-router (`agent_loop` `auth_token`, cloud `auth_jwt`), to aura-api uploads (`event_loop/uploads/api.rs`), to the phone-link relay (`phone_link/link.rs`, which reads `CredentialStore`), and to billing through the gateway. aura-api accepts only zauth EdDSA tokens, so uploads and the relay are refused today.

zauth's email sign-in, from its source in `~/code/zauth`:

- `POST /v1/auth/login/email/init` takes `{email, credential_request}`. The request is base64 of opaque-ke's binary `CredentialRequest`. The answer is `{login_state_id, credential_response}`, where the response is base64 of **serde_json** bytes of the `CredentialResponse`.
- `POST /v1/auth/login/email/finish` takes `{login_state_id, credential_finalization}` (binary, base64). It answers `{access_token, refresh_token, session_id, machine_id, expires_at, warning?}`.
- `POST /v1/auth/refresh` takes `{refresh_token, session_id, machine_id}` and answers `{access_token, refresh_token, expires_at}`. Refresh tokens rotate, and **a reused one revokes the session**.
- `POST /v1/session/revoke` takes `{session_id}` and the bearer, and answers 204. Errors are `{error: {code, message}}`.
- The suite is `ZeroAuthOpaque`: Ristretto255 OPRF, `TripleDh<Ristretto255, Sha512>`, `argon2::Argon2<'static>` with default parameters. It needs `opaque-ke` 4 with `argon2`, `ristretto255` and `serde`, plus `argon2` 0.5 and `sha2` 0.10.

## Decisions

- **zID is the only sign-in** (option B). The zOS client crate, its storage and `/login zos` go. `ProviderKind::Zos` becomes `ProviderKind::Zid` (id `zid`, label `zID`). `Owner::Zos` becomes `Owner::Zid` (serde tag `zid`, shown `zid:<id>`). Its field stays `user_id`, documented as the zID identity id: the token's `sub`, the user aura-api uses. Keeping the name keeps the churn mechanical.
- **Nothing made under zOS ids is migrated.** Vault index entries owned by `zos` are dropped when the index is read: links are read one by one and unreadable ones are skipped, so local links survive. A zID sign-in and sign-out delete the old zOS slot (`aura/credentials`, `credentials.json`). Cloud owner tags made under zOS no longer match. aura-db personal orgs are now keyed by the zID identity (`db_shadow`, `db_verify`).
- **The identity id comes from the access token's `sub`**, decoded without verification. aura-api verifies the token and uses the same `sub`, and decoding it costs no extra call. A login without a `sub` is refused as malformed.
- **One bearer for everything.** aura-api (uploads, relay) gets the zID token. So do aura-router and aura-gateway (models, credits, plan fallback, billing) and cloud `auth_jwt`, which will refuse it until they accept zauth tokens.
- **Notes sync is left alone.** It is sent no token (`set_sign_in` calls and `notes::zos_token` go, and the sync runs signed out) until the new member's aura-api notes routes take over.
- **The plan-limit fallback keeps its `zos` setting word and "zOS credits" wording.** It names aura-router's credits route, not a sign-in, and renaming it would rewrite stored settings for no gain. Its "signed in" check becomes the zID session.
- **The phone (`aura-mobile`, iOS bridge) is out of scope.** It still signs in to zOS, so the phone link works end to end only after the phone moves to zID. That goes in the report as the next step.
- **Router token freshness.** zID access tokens last 15 minutes. A keeper task in aura-app refreshes about 5 minutes before expiry. The stall sweep (every 60 s) copies the current token into `agent_loop` unless `AURA_GATEWAY_JWT` set one from the environment. Uploads and the relay ask `AuthManager` for a fresh token on each call.

## Phase 1: zauth client crate (`crates/auth/aura-auth-zid`, replaces `aura-auth-zos`)

- `aura_core_auth`: replace `StoredSession` with `ZidSession`, which holds `access_token`, `refresh_token`, `session_id`, `machine_id`, `identity_id`, `email`, `expires_at` and `created_at`. It has `owner()`, `display_name()` (the email) and `expires_within(now, secs)`, and a `Debug` that hides tokens. `IdentityProvider` gets `login`, `refresh(&ZidSession)` and `logout(&ZidSession)`.
- `aura-auth-zid`: `ZidClient` (default origin `https://zauth.zero.tech`, `with_origin` for tests, 30 s timeout, 10 s connect, no redirects) offers `login`, `refresh` and `revoke`. It also has `opaque.rs` (the suite), `token.rs` (`sub` from the JWT payload) and `error.rs`. `ZidError` maps to `AuthError`: login 4xx becomes `Rejected` ("That email and password were not accepted"), refresh 400/401/403/404 becomes `ReauthRequired`, network and 5xx become `Unavailable`. Messages are redacted and truncated as the zOS client did.
- Tests use an in-process axum stub of zauth built on a real opaque-ke `ServerSetup` and `ServerRegistration`. They cover a successful login (identity id from `sub`), a wrong password refused, refresh rotating tokens, a refused refresh read as reauth, revoke sending the bearer and session id, and the wire encodings.
- Workspace: drop `aura-auth-zos` from the members and add `aura-auth-zid`. Add `opaque-ke`, `argon2` and `sha2` to the workspace deps, then run `cargo hakari generate && cargo hakari manage-deps`.

## Phase 2: vault and `AuthManager` (`crates/auth/aura-auth`)

- `vault/zos.rs` becomes `vault/zid.rs`. It keeps the same cache (TTL, background re-read, generation guard), now over keyring `aura/zid` with fallback `zid.json`. Its methods are `zid_session`, `save_zid_session`, `clear_zid_session`, `read_zid_session_now` (bypasses the cache and errors when the keyring didn't answer) and `forget_zos_session`.
- The `Index.links` deserializer skips entries that don't parse, with one warning.
- `Identity::Zid(ZidSession)` and `ZidAccount { email, identity_id, signed_in_at }` replace their zOS forms. `AuthSummary` fields become `zid_user` and `zid_account`, `move_local_links_to_zos` becomes `move_local_links_to_zid`, and `CredentialStore` is removed.
- New: `login_zid`, `logout_zid` (best-effort revoke, then clear), and `zid_access_token(margin_secs) -> Result<Option<Zeroizing<String>>>`. The last one refreshes under an in-process mutex plus the cross-process `FileLock` (`auth/locks/zid.lock`), re-reading the stored session under the lock so a rotated refresh token is never spent twice. A refused refresh clears the session and returns `ReauthRequired`. A network failure keeps it and returns the current token while it is still valid. Every refresh calls `note_renewal`.
- Tests: update the existing manager and vault tests to zID, and add cases for refresh-on-expiry, refresh across two managers sharing a vault (one refresh, no reuse), a refused refresh signing out, and a `zos`-owned link being dropped while a local link stays.

## Phase 3: callers, run side by side after Phase 2

- **The core rename.** `ProviderKind::Zos` and `Owner::Zos` become their zID forms across the repo, including `aura-model` (`Router` needs `Zid`), `aura-gate-route` fixtures, `aura-engine-cloud` (`names.rs`, `plans.rs`) and tests. String ids `"zos"` that mean the sign-in become `"zid"` (`account_slug`, `hud/indicators`, `messages.rs`); the plan-fallback `zos` stays.
- **aura-app.**
  - `event_loop/auth.rs` login, logout and whoami go through zID. `uploads/api.rs` and `phone_link/link.rs` take a fresh `zid_access_token`. The `SignIn` trait in `aura-exec-tools/src/uploads/api.rs` becomes async.
  - The keeper task is new, and the sweep syncs `agent_loop.auth_token`.
  - Cloud `auth_jwt`, `keyring.rs` after-unlock, `models.rs` `zos_signed_in` (becomes `zid_signed_in`), `db_shadow` and `db_verify` move to zID.
  - The notes token calls are removed.
  - Billing's signed-out text says to sign in with zID.
- **UI and CLI.**
  - In aura-ui, `ZosAccountView` becomes `ZidAccountView { email, identity_id, signed_in_at_ms }`.
  - In the terminal UI, the profile shows zID, its email, identity id and sign-in date. `/login` and `/login zid` start the email and password form, `/logout` and `/logout zid` sign out, and `zos` answers that zOS sign-in was removed.
  - The aura-desktop snapshot fixtures follow these changes.
  - The CLI's `aura login` defaults to `zid`, and the others are `aura logout`, `aura whoami` and `aura auth move --to-zid`.
- **E2E suite.** `tests/it/common/auth.rs` and `e2e_full/jwt.rs` move to zID with `E2E_ZID_EMAIL` and `E2E_ZID_PASSWORD`.
- **Docs.**
  - In the README, a "Signing in" section records option B and why, says nothing made under zOS ids (links, cloud names, orgs) is migrated, and lists what refuses zID tokens until it accepts zauth: aura-router and aura-gateway (cloud models, Aura credits, plan-limit fallback, cloud machines' model calls, billing through z-billing) and the phone app until it moves to zID.
  - Update `docs/attachments.md`, `docs/native-app.md`, `docs/running.md` and `docs/cli.md` where they describe the zOS sign-in.
  - Add a changelog entry at `changelog.d/<branch>.md`.

## Live check (production zauth, throwaway identity)

A scratch program in `/tmp`, never in the repo and never touching `~/.aura` or the keyring, does the following:

1. Creates a disposable mailbox (mail.tm).
2. Registers through OPAQUE (`/v1/identity/email/register/init` and `/finish`) and opens the emailed link through `POST /v1/auth/email/verify` with the pending secret.
3. Signs in with `aura_auth_zid::ZidClient` and sends `GET` for an unknown upload to `https://api.aura.ai`, expecting 404, not 401.
4. Refreshes and checks again, then revokes the session and all sessions (`/v1/session/revoke-all`) and confirms a 401 after that.

If zauth won't mail that domain, the fallback is a wallet sign-up with a random key, which checks token acceptance only, and the report says so. aura-api sign-in and `/v1/me` can't be checked until aura-db's tables exist (RUS813's migrations); that is reported as what's left.

## Finish

From `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `bash scripts/check_file_size.sh`. Then `git_ship`.
