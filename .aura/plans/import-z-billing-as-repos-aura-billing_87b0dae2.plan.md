---
name: Import z-billing as repos/aura-billing
overview: Bring cypher-asi/z-billing (master, 93 commits) into the monorepo as repos/aura-billing with its history, using the same filter-repo plus unrelated-histories merge the gateway used. Then make the smallest changes that get fmt, clippy -D warnings, tests and the 500-line limit passing, wire it into the queue, changelog tooling, CI templates and docs, and ship it.
created_at: 2026-12-06T05:26:02Z
author: fe3f073617c9ae3f63cebaacf66a2e9f79fbb012ec60afea8c832ae55e66f601
model: claude/claude-opus-5-5
machine: aura-rus590-fe3f
todos:
- id: import
  content: git_start_task, fresh clone, filter-repo to repos/aura-billing, merge --allow-unrelated-histories, then rustfmt and clippy --fix commits
  status: pending
- id: core
  content: 'z-billing-core/client/lago: split pricing.rs (per-provider rate fns, tests.rs), fix remaining clippy, drop unused dep'
  status: pending
- id: store
  content: 'z-billing-store: split rocks.rs and postgres.rs, fix its clippy warnings'
  status: pending
- id: service
  content: 'z-billing-service: split handlers and stripe client and 4 test files, fix clippy, update 3 stale usage tests'
  status: pending
- id: plumbing
  content: queue-check.sh billing check + queue_check/billing.rs test, Project::BILLING, aura-cli value_parser
  status: pending
- id: docs
  content: CHANGELOG/changelog.d for billing, fragments, CI template, CODEOWNERS, READMEs, docs/monorepo.md 10.7b
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, tests (--all-features), size check and harness tests; git_ship; report to COO2
  status: pending
---

# Import z-billing as repos/aura-billing

Bring cypher-asi/z-billing (master, 93 commits) into the monorepo as repos/aura-billing with its history, using the same filter-repo plus unrelated-histories merge the gateway used. Then make the smallest changes that get fmt, clippy -D warnings, tests and the 500-line limit passing, wire it into the queue, changelog tooling, CI templates and docs, and ship it.

## Todos

- [ ] git_start_task, fresh clone, filter-repo to repos/aura-billing, merge --allow-unrelated-histories, then rustfmt and clippy --fix commits
- [ ] z-billing-core/client/lago: split pricing.rs (per-provider rate fns, tests.rs), fix remaining clippy, drop unused dep
- [ ] z-billing-store: split rocks.rs and postgres.rs, fix its clippy warnings
- [ ] z-billing-service: split handlers and stripe client and 4 test files, fix clippy, update 3 stale usage tests
- [ ] queue-check.sh billing check + queue_check/billing.rs test, Project::BILLING, aura-cli value_parser
- [ ] CHANGELOG/changelog.d for billing, fragments, CI template, CODEOWNERS, READMEs, docs/monorepo.md 10.7b
- [ ] Run fmt, clippy -D warnings, tests (--all-features), size check and harness tests; git_ship; report to COO2

<!-- end of generated header: edit below -->

## What z-billing is (surveyed from a clone of `master` at `6015af2`)

The GitHub App can read the repo: `git ls-remote` and a clone both work, so access isn't a blocker. z-billing is Rust 2021 only. It is one Cargo workspace with its own `Cargo.lock`, about 17k lines in 79 files and 93 commits on `master`, mostly by shahroz-wilder. The upstream default branch is `master`, not `main`. There are 13 PRs and 10 `codex/*` branches; following the gateway's D3, only `master` comes in. The repo has no `.github/` folder, so nothing in it touches workflows, which the App can't push.

| Crate | What it does |
|---|---|
| `z-billing-core` | Domain types: accounts and `Plan` (Mortal free, Pro $20, Crusader $60, Sage $200, plus legacy aliases), subscriptions, credits (1 Z credit = $0.01), usage events, and the LLM rate cards with markup and long-context pricing (`pricing.rs`) |
| `z-billing-store` | The `Store` trait with a Postgres backend (`PgStore`, sqlx migrations, no `query!` macros) and a RocksDB backend (default feature, used by the tests) |
| `z-billing-service` | The axum 0.7 server, binary `z-billing-service`. It does JWT auth (RS256 JWKS or HS256), service-to-service auth by API key, and admin auth by admin key. It integrates with Stripe (checkout, portal, webhooks), Lago (usage forwarding, webhooks), Mixpanel and the Anthropic cost sync |
| `z-billing-client` | The HTTP client that other services, such as the gateway, call it through |
| `z-billing-lago` | Lago deployment tooling that drives Docker Compose |

These are the APIs the Profile Billing work will use:
- Under `/v1`: `accounts` and `accounts/me` (get, delete); `credits/balance`, `transactions`, `purchase`, `auto-refill`, `add` (admin), `signup-grant`, `daily-grant` and `referral-grant`.
- Also under `/v1`: `subscriptions/checkout`, `subscriptions/portal` and `subscriptions/me`; `payments`; and `usage` plus `usage/batch`, `usage/quote` and `usage/check` for services.
- Under `/api/subscriptions` (zos-compatible): `zero-pro`, `status` and `cancel`.
- Also `/webhooks/stripe`, `/webhooks/lago`, `/ws/balance`, `/checkout/success|cancelled` and `/health`.

## What fails today, measured

- **fmt:** rustfmt would change 10 files (47 hunks).
- **clippy:** the workspace turns on `clippy::all` and `pedantic` as warnings, with `missing_docs` set to warn in each crate. Run with `-D warnings`, it reports about 210 warnings. Most are mechanical: 62 format-arg inlines, redundant closures, raw-string hashes, `single_match_else`. There are also 8 functions over clippy's default 100 lines, including the 620-line `PricingConfig::default`, plus about 20 missing docs and 6 `#[ignore]` without a reason. Cargo also warns about an unused `rust-version` in `[workspace.package]` and an unused `z-billing-core` dependency of the client.
- **tests:** a plain `cargo test --workspace` fails every HTTP integration test with 401. Their auth bypass is compiled only with `#[cfg(any(test, feature = "test-auth"))]`. With `--all-features`, everything passes except 3 tests in `tests/usage.rs`. Those tests send 1M input tokens, which crosses the xAI and OpenAI long-context thresholds added in `83421b5` and `ff68a23`, so they charge double and the old expectations (300, 2100, 240) are out of date. The unit tests in `pricing.rs` already cover long-context pricing as intended.
- **The 500-line limit:** 11 files are over it. They are `pricing.rs` (1957), `handlers/webhooks.rs` (1341), `handlers/credits.rs` (1164), `handlers/usage.rs` (1084), `rocks.rs` (722), `postgres.rs` (715), `stripe/client.rs` (605), and the tests `stripe_integration.rs` (723), `lago_integration.rs` (653), `usage.rs` (615) and `live_api.rs` (550).
- **Secrets and services:** the Stripe tests (9 ignored, plus 1 in `credits.rs`) and `live_api.rs` (6 ignored, against a live service) need keys or a running service. Nothing tests `PgStore` against a live Postgres. Building RocksDB needs clang and libclang, which the queue and cloud machines have because the harness also uses RocksDB. Running the service needs `DATABASE_URL` or the RocksDB `DATA_DIR`, plus `SERVICE_API_KEY`; Stripe, Lago, Mixpanel and the zos settings are optional. The README points to `.env.example` and `docs/api.md`, but neither exists.

## How it comes in (commits on one branch, as monorepo.md §4 and §10.5 did)

1. **Import.** Make a fresh clone into a folder on disk; `/tmp` is a 7.9 GB tmpfs and filled up during the survey. Rewrite it with `git filter-repo --to-subdirectory-filter repos/aura-billing`. If filter-repo is missing, install it with `pip install --user git-filter-repo`, or fall back to `git filter-branch --index-filter` with the `update-index --index-info` path-prefix recipe. Then `git merge --allow-unrelated-histories` its `master` into the task branch as a normal merge commit. No squash, and nothing renamed.
2. **rustfmt pass.** Run `cargo fmt --all` in `repos/aura-billing` and nothing else.
3. **Clippy, mechanical.** Run `cargo clippy --fix --workspace --all-targets --all-features --allow-dirty`, then fmt.
4. **The rest of the gates,** by hand and split by crate (below).
5. **Plumbing and docs** (below).

All cargo commands run in `repos/aura-billing` with the default `CARGO_TARGET_DIR` (`/workspace/target`, on disk).

## Smallest changes to pass the gates

- **Crate names stay `z-billing-*`, and the binary stays `z-billing-service`.** Its Render deploy and the gateway's `Z_BILLING_*` settings depend on them. A rename like the gateway's (D8) is a later decision.
- **Tests run with `--all-features`,** in the queue, the CI template and the README. `test-auth` is a security bypass, so compiling it in always (the rule in `.cursor/rules.md` 1.6) would be wrong. Moving it out of the feature is left to the review.
- **No `clippy.toml` copy for now.** With pedantic on, the repo's 50-line threshold would add dozens of `too_many_lines` failures. The project stays on clippy's default of 100 until the review.
- **Remaining clippy warnings:** add the missing docs, give `#[ignore]` a reason, and fix the rest the way clippy suggests. Where a function is over 100 lines and isn't split by the file moves, put `#[allow(clippy::too_many_lines, reason = "...")]` on that one function.
- **The 3 stale tests** in `tests/usage.rs` keep their requests. Their expected cost and balance change to the long-context charge the pricing gives, with comments that say why.
- **Splits move code only.** Each over-limit file becomes `foo/mod.rs` plus submodules, with its `#[cfg(test)] mod tests` moved into `tests.rs`, and further split where it is still over 500 lines.
  - `PricingConfig::default` becomes one `fn` per provider section (Anthropic, OpenAI, xAI, Google, DeepSeek and Moonshot, Fireworks), each taking `&mut HashMap<ModelKey, LlmPricing>`. They live in `pricing/rates/*.rs`, and `default()` calls them in the same order, so the map is identical.
  - Over-limit integration tests become `tests/<name>/main.rs` plus modules. They reach the shared helpers with `#[path = "../common.rs"] mod common;`, so test names and binaries stay the same.
- Drop the unused `z-billing-core` dependency of `z-billing-client`. Make the crates inherit `rust-version`, or remove the field, whichever builds; the lockfile needs newer than 1.75 anyway.

## Wiring it into the monorepo (as zui was in `6910004f80`)

- **`.aura/queue-check.sh`:** add `BILLING_DIR=repos/aura-billing`. A change there runs `cargo fmt --all --manifest-path … -- --check`, then its own build (`--lib --bins --tests --examples --all-features`) or test (`--all-features`). The check is skipped while its `Cargo.toml` is missing. The harness doesn't depend on it. A change only to its `changelog.d/` or `CHANGELOG.md` runs the fragment check alone. `TOP_EVERY` and the no-merge case run it too. Update the header comment.
- **`repos/aura-harness/tests/it/queue_check/`:** add `billing.rs`, modeled on `zui.rs`, with `at()` mapping `aura-billing/`. Existing cases are unchanged, because their repos have no billing manifest.
- **`aura-exec-merge-queue` `changelog/project.rs`:** add `Project::BILLING` (name `aura-billing`, root `repos/aura-billing`) to `PROJECTS`, with test rows, and update the doc comments in `changelog.rs`. Add `aura-billing` to the `value_parser` in `aura-cli` `cli/changelog.rs`.
- **The billing project's own files:** `repos/aura-billing/CHANGELOG.md` and `changelog.d/README.md` in zui's format, plus this branch's fragment there and one in the harness's `changelog.d/`.
- **`.github/ci-workflows/aura-billing.yml`:** fmt, then `clippy --workspace --all-targets --all-features --locked -D warnings`, then `test --workspace --all-features --locked`, run from `repos/aura-billing` on `paths` filters like `gateway.yml`. It installs clang and libclang for RocksDB. `install-ci-workflows.sh` picks it up by glob.
- **CODEOWNERS:** `/repos/aura-billing/ @real-n3o`.
- **Docs and READMEs:** the root `README.md` table and build line; `docs/README.md`; and `docs/monorepo.md`. In `monorepo.md`: the status line, the §10 tree, a new §10.7b "aura-billing" covering what it is, the import method, kept names, `--all-features`, no `clippy.toml` yet, secrets and the Render note; a row in §10.10's workflow table; and a Progress line. Also a note in `repos/aura-billing/README.md` on building from this folder and testing with `--all-features`.
- **Size check:** `check_file_size.sh` already covers every tracked `.rs` under the top, so it needs no change. After the splits it must pass.

## Checks before shipping

From `repos/aura-billing`, run:
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
- `cargo test --workspace --all-features --locked`

From the top, run `bash repos/aura-harness/scripts/check_file_size.sh`. In the harness, run `cargo test -p aura --test it queue_check::` and `cargo test -p aura-exec-merge-queue changelog`, plus clippy for the changed harness crates. Then `git_ship`, with no squash. Check that the push isn't refused: the import adds no `.github/workflows/` file.

## Decisions

- **Import only `master`.** The `codex/*` branches and open PRs stay in z-billing (as D3).
- **Keep the crate and binary names.** Renaming them to `aura-billing-*` is a later decision, because Render and the gateway's `Z_BILLING_*` depend on them.
- **The repo isn't frozen or archived, and Render isn't switched.** Those wait for the user, as with the gateway.
- **`--all-features` is the test command,** and `clippy.toml` waits for the review.
