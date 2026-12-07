# ZERO Payments: integration status and handoff

**Hold the switch.** Profile implements the checked-in **z-billing** contract. This change does not establish that `billing.zero.tech` implements it. `repos/z-billing` remains its own workspace. No ZERO provider adapter, production credentials or deployment changes are included.

## Evidence

- Both `git ls-remote https://github.com/zer0-os/zero-payments-server HEAD` and the GitHub repository API returned not found with the runner's access. Public `/openapi.json` and `/docs` on `billing.zero.tech` returned 404. This establishes neither that the repository does not exist nor what authentication the service uses. A shared key-ID comment in z-billing is not a contract.
- Desktop gets the first nonblank `AURA_GATEWAY_URL`, then `AURA_ROUTER_URL`, otherwise `https://aura-router.onrender.com` (`gateway_env.rs`). A screenshot is consistent with that default, but does not identify which variable a packaged desktop received. The canonical `https://router.aura.ai` is not a client-side fallback. No hostname change is included.
- `repos/aura-gateway/crates/server/src/router.rs` registers four authenticated billing reads and three subscription actions. From this runner, unauthenticated GETs of `/v1/billing/account` and an unregistered sibling path returned 404 on **both** hosts. No redirects followed, tokens sent or live actions tried. This does not distinguish an old deployment, an edge rule, or a deliberately hidden route. The loopback test exercises the routes in source, not a deployed revision.
- Do **not** substitute `billing.zero.tech` into `Z_BILLING_URL`: that setting is also used for credit checks and usage writes with the gateway's service credential. Profile instead forwards the signed-in user's bearer. The intended recipient and authorization model must be verified separately for each credential class.

## Reproduce the local integration test

Run from the monorepo root (Rust toolchain and `jq` required). These workspaces have no runtime dependency on each other. The companion test executable's path is obtained from Cargo, not inferred from a target directory layout.

```bash
set -euo pipefail
PROFILE_TEST_BIN=$(cd repos/aura-harness && cargo test --locked -p aura-app --lib \
  --no-run --message-format=json | jq -r 'select(.target.name? == "aura_app" and .executable?) | .executable')
export PROFILE_TEST_BIN
(cd repos/aura-gateway && cargo test --locked -p aura-gateway-server desktop_gateway_provider -- --ignored)
```

This runs the shared desktop session's load and action code, the real gateway router and JWT validator, and an in-memory z-billing-shaped provider. Two synthetic users see different balances and credit history. The fixture accepts only their individual tokens. Alice selects Sage; the test records the hosted checkout and portal destinations, then requests cancellation and observes the fixture subscription state. The provider asserts one POST per action. No browser opens, no card is collected and nothing is purchased or cancelled at a payment processor. This is not a desktop window click-through, an interactive sign-in, a provider-idempotency test, a Stripe webhook test or a ZERO sandbox result.

## Local verification results

- Gateway workspace: `cargo test --workspace --locked` passed (179 tests). The ignored cross-workspace fixture was then run explicitly and passed.
- Harness: `cargo test --locked -p aura-app -p aura-ui -p aura-ui-terminal -p aura-desktop -p aura-auth-kit` passed (6,381 tests; default ignored tests not counted). The desktop dock test covers selecting Billing; component tests cover rejecting an old identity’s response, blocking repeat checkout and requiring confirmation before cancellation. These UI tests are separate from the loopback transport test.
- Both workspaces passed formatting checks and warnings-denied Clippy on the affected packages and targets. No deployment, provider sandbox session, production token, real card or real subscription was used.

## Rollout and rollback gates

1. Obtain read access or a pinned owner-supplied snapshot of the named repository and its deployed revision. Verify method/path, request/response, issuer/audience/scopes and account binding for plan catalogue and checkout, balance and ledger pagination, subscription state/cancel timing, and hosted card management. Verify hosted origins, error semantics, webhook completion and replay/idempotency guarantees. A generic payment list is not a card-management API. If a capability is absent, mark it unavailable; do not substitute a direct charge or collect PAN/CVC.
2. Implement only those verified differences at the gateway. Keep the existing z-billing metering path separate. If the owner requires a service secret or exchange, provision it through the gateway secret store; never accept an arbitrary account ID from the desktop or send the secret to it. Do not copy secrets into tickets, fixtures or logs.
3. Obtain an explicitly authorized test gateway revision, isolated ZERO sandbox and two pre-existing test identities/accounts. Record the packaged desktop's effective gateway **origin** (no credentials), DNS/edge mapping and deployed route table. Exercise both users, signed-out and expired sessions, plan confirmation/decline, retries and ambiguous completions, portal card capability, cancellation, and ledger reconciliation against sandbox records. Stripe/processor test mode and isolated webhook destinations must be attested. Do not try these checks against live accounts.
4. Release only with named gateway/provider owners, the [existing cutover gates](billing.md#billing-cutover-gates), and recorded rollback artifact/configuration. On wrong-account data, wrong hosted origin, unexpected writes, duplicate sessions, or missing routes, stop new actions. Restore the paired known-good gateway revision and settings; do not merely switch hostnames. Reconcile already-started sessions/webhooks and ledger entries before retrying anything. Rolling back code does not reverse payments, subscriptions or provider state.
