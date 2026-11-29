# Mono-repo: aura-harness plus aura-gateway

Status: **in progress.** The gateway is in `gateway/`, and steps 1 to 6
of section 6 are done. What is left waits for the user (see Progress, at
the end).

This repo becomes the mono-repo for all of Aura. The harness, which is
everything here today, stays one project in it. `cypher-asi/aura-router`
comes in as the second project, renamed **aura-gateway**, because "Gate"
already names the harness's own model router (`aura-gate*`).

## 1. What aura-router is

Facts are from a clone of `https://github.com/cypher-asi/aura-router`,
`main` at `ebf0f18`, taken 2026-11-28.

| | |
|---|---|
| What it does | The LLM proxy and billing router for AURA. Clients send model calls to it. It checks the user's JWT and credit (z-billing), calls the provider with the platform key, and records usage (aura-network, aura-storage). It also proxies image, video and 3D generation and S3 uploads. |
| Language and build | Rust 2021 only: one Cargo workspace with its own `Cargo.lock`, about 15.5k lines. `cargo test --workspace` passes 154 tests with 5 warnings. |
| Crates | `aura-router-core` (`crates/core`), `aura-router-auth` (`crates/auth`), `aura-router-proxy` (`crates/domain/proxy`), and `aura-router-server` (`crates/server`), which builds the binary `aura-router-server`. |
| Main dependencies | axum **0.7** (the harness is on 0.8), tokio, reqwest 0.12, jsonwebtoken 9, aws-sdk-s3, image. |
| Deploy | Render, at `https://aura-router.onrender.com`. The repo has no `render.yaml`, Dockerfile or CI, so the service is set up in the Render dashboard; the README says "Render uses PORT 10000". I can't see the dashboard: its build and start commands, branch and auto-deploy setting need checking there. |
| CI | None: there is no `.github/` folder. |
| Secrets and config | Environment only. `.env` is gitignored, and a scan of the history for key patterns found nothing committed. The variables, from `.env.example`, the README and the code: `PORT`, `AUTH0_DOMAIN`, `AUTH0_AUDIENCE` (value `aura-router`), `AUTH_COOKIE_SECRET`, `INTERNAL_SERVICE_TOKEN`, `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `XAI_API_KEY`, `MOONSHOT_API_KEY`, `DEEPSEEK_API_KEY`, `FIREWORKS_API_KEY`, `GOOGLE_API_KEY`, `ARK_API_KEY`, `TRIPO_API_KEY`, `Z_BILLING_URL`, `Z_BILLING_API_KEY`, `AURA_NETWORK_URL`/`_TOKEN`, `AURA_STORAGE_URL`/`_TOKEN`, `AWS_REGION`, `S3_BUCKET_NAME`, `WATERMARK_PATH`, `CORS_ORIGINS`, `RATE_LIMIT_RPM`, `RUST_LOG`. |
| History | 135 commits on `main` (143 across all branches), by shahroz-wilder, dominic, n3o and two others. Last push 2026-10-16. |
| Open work | PR #23 (`codex/fix-kimi-thinking-replay`, "preserve managed Kimi reasoning replay"), and 18 `codex/*` branches, most of them already merged. |

How the harness uses it today: 74 files refer to it as a client. They use
the URL `https://aura-router.onrender.com` and the env vars
`AURA_ROUTER_URL` (the node's generation proxy) and `AURA_ROUTER_JWT`
(e2e auth), plus names in the UI, docs and protocol bindings.

## 2. Target layout

```
/                      the harness, unchanged: Cargo.toml (root workspace), crates/, src/, tests/, workspace-hack/, scripts/, docs/, changelog.d/
gateway/               aura-gateway: its own Cargo workspace and Cargo.lock
  Cargo.toml
  crates/{core,auth,server,domain/proxy}
  docs/  assets/  changelog.d/  CHANGELOG.md  .env.example  README.md
docs/monorepo.md       this file; the map of the repo's projects
```

**The harness stays at the root.** Moving it into `harness/` would change
every path:
- the open PRs (#163, #164, #165);
- the merge queue config;
- the invariant patterns (`crates/...`);
- cloud snapshot fingerprints;
- `.cursor/rules.md`, the docs and the agents' instructions.

That breaks in-flight work for an unchanged result. If a top-level
`harness/` is wanted anyway, it is decision D1 and its own late PR, made
when the queue is quiet.

**The gateway is its own Cargo workspace in `gateway/`**, not more groups
under `crates/`:
- It is a production service with its own deploy. One workspace would put
  it under hakari's unified features (`workspace-hack`), so its server
  would build the harness's feature set, tokio `test-util` included.
- It would also force an axum 0.7 to 0.8 move as the price of the import.
- Kept apart, its `Cargo.lock`, build and Render deploy stay exactly as
  they are, and only the root directory changes.
- It can join the root workspace later, as its own step, once it has moved
  to axum 0.8.

The root workspace lists its members explicitly. It gets
`exclude = ["gateway"]` so cargo never takes the gateway's crates as its
own.

## 3. The rename: aura-router to aura-gateway

| Today | After | Where |
|---|---|---|
| crates `aura-router-core`, `-auth`, `-proxy`, `-server` | `aura-gateway-core`, `-auth`, `-proxy`, `-server` | `gateway/**/Cargo.toml` |
| `aura_router_*` paths in the code | `aura_gateway_*` | `gateway/crates/**/*.rs` |
| binary `aura-router-server` | `aura-gateway` | `gateway/crates/server/Cargo.toml` `[[bin]]` |
| `RUST_LOG` default `aura_router=debug` and the log lines "aura-router starting/listening" | `aura_gateway=debug`, "aura-gateway …" | `server/src/main.rs`, `.env.example` |
| README and `docs/api.md` titles and prose | aura-gateway | `gateway/README.md`, `gateway/docs/api.md` |
| `AUTH0_AUDIENCE=aura-router` | **unchanged**: it is the Auth0 API identifier, and changing it breaks every token | `.env.example` |
| `aura-router.onrender.com` | unchanged until D4: it is the live URL every client calls | Render, harness defaults |
| harness `AURA_ROUTER_URL`, `AURA_ROUTER_JWT` | done: `AURA_GATEWAY_URL`/`AURA_GATEWAY_JWT`, the old names kept as aliases (D5); every reader goes through `aura_config::gateway_env`, and the new name wins when both are set | `aura-node`, `aura-config`, the tests |
| harness UI, doc and comment mentions of "aura-router" | "aura-gateway" | the 74 files of section 1, in their own PR |

The gateway reads no `AURA_ROUTER_*` variables itself, so its own env
names don't change.

### Is "aura-gateway" unambiguous here?

There are no package collisions: no crate in either workspace is named
`aura-gateway*`. Three nearby names need keeping apart:

| Name | What it is |
|---|---|
| **Gate**, crates `aura-gate`, `aura-gate-route`, `-judge`, `-lead`, ... | The harness's in-process model router: it picks the model for each call. |
| **aura-gateway**, `gateway/` | The hosted LLM proxy and billing service the clients call. |
| `aura-node`'s `gateway` module (`crates/surface/aura-node/src/gateway/`) | The node's HTTP/WS API. |

Two sharp edges come with these names:
- **The prefix.** `aura-gate*` matches `aura-gateway-*` as a glob or a
  grep. Separate workspaces keep `cargo -p` apart, but scripts and people
  should match `aura-gate-*` or `aura-gate` exactly. I'll add this to
  `docs/development.md`.
- **The word "gateway".** `aura-node`'s module now shares it. Renaming
  that module (for example to `api`) is a large harness move; it is
  optional decision D6, and the default is not now.

## 4. Bringing in the history

The method is **`git filter-repo --to-subdirectory-filter gateway`** on a
fresh clone of aura-router, renaming nothing else. That clone is then
merged into a harness branch with `git merge --allow-unrelated-histories`,
as a normal merge commit with no squash.

Why this, and not `git subtree add`:
- After `subtree add`, the gateway's old commits still have their files at
  the root (`crates/...`). `git log -- gateway/...` and `git blame` then
  stop at the subtree merge.
- With filter-repo, every old commit already has its files under
  `gateway/`. `git log`, `blame` and `log --follow` work across the whole
  history with no extra flags.
- The only cost is that the imported commits get new hashes. aura-router
  itself is left untouched, so its hashes, tags and PR links keep working
  there.

The import brings only `main`. PR #23 and the `codex/*` branches stay in
aura-router (D3).

## 5. What has to change so nothing breaks

**Merge queue.**
- Today `.aura/merge-queue.toml` is absent and the checks are inferred:
  `cargo build --workspace` / `cargo test --workspace`.
- Add the file, with `test = "bash scripts/test-changed.sh"`. The queue's
  trial merge is `--no-ff`, so `HEAD^1` is the target. The script diffs
  `HEAD^1..HEAD`:
  - harness paths changed (anything outside `gateway/`): run
    `cargo test --workspace`;
  - `gateway/**` changed: run
    `cargo test --manifest-path gateway/Cargo.toml --workspace`;
  - both, or no merge commit to compare: run both.
- `build` follows the same split. This way a gateway-only change never
  runs the harness's roughly 7,400 tests.
- Within the harness, only the crates the change can break are checked:
  the members whose folders it touches, and every member that depends on
  them (`cargo tree --invert`, normal, build and dev edges). A change to
  what every crate builds with (root `Cargo.toml`, `Cargo.lock`, the
  toolchain, lint or cargo config, `scripts/`, `workspace-hack/`, the
  queue config, or a file outside every crate) checks the whole
  workspace, and so does a `cargo tree` that fails. Docs, changelog
  fragments and plans alone check nothing in the harness.
  `AURA_QUEUE_SELECT=0` turns this off.
- Tests run with cargo-nextest when it is installed, then `cargo test
  --doc` for the picked crates that keep doctests; else `cargo test`.
  `AURA_QUEUE_NEXTEST=0` forces `cargo test`. A failed test check is read the same
  under either runner: the queue names the failing tests and shows their
  output from libtest's or nextest's lines (`failure.rs`), and reruns a
  plain `cargo test` or `cargo nextest run` check by name, a script such as
  `queue-check.sh` whole.
- Checks build into the queue's own cache, `<work folder>/cargo-target`
  next to its worktree (`RepoPaths::check_cache`), local queue and cloud
  runner alike, unless the caller sets another `CARGO_TARGET_DIR`.

**Cloud snapshot builds.** The project build is
`cargo fetch && cargo test --workspace --no-run` at the root, which doesn't
reach `gateway/`. That is unchanged and correct: harness snapshots don't
build the gateway, and the only cost is a slightly larger bundle (the
gateway's whole history packs to about 0.5 MB).

**Hakari and workspace-hack.** Untouched, because the gateway is a
separate workspace. I'll check that `cargo hakari generate &&
cargo hakari manage-deps` leaves no diff in every PR.

**`scripts/check_file_size.sh`.**
- It counts every tracked `.rs` file, and the gateway has 8 files over 500
  lines, up to 2,660 (`server/src/handlers/proxy.rs`).
- Default: exempt `gateway/` at import, the way `evals/` is exempt, then
  split those 8 files in follow-up PRs and drop the exemption.
- Done (step 6): the gateway's 9 files over 500 lines are module folders
  now, moved without changing code, and the size check covers `gateway/`.

**`scripts/check_invariants.sh`.** It scans the whole repo
(`rg ... --type rust .`) for harness rules: who may write the store, who
may run git, and so on. It gets `--glob '!gateway/**'`. The harness's
invariants are about the harness.

**Changelog fragments.**
- Per project: `changelog.d/` stays the harness's, and the gateway gets
  `gateway/changelog.d/` and `gateway/CHANGELOG.md`.
- Done (step 4): the fragment rules know both projects
  (`aura-exec-merge-queue` `changelog::Project`). `git_ship` refuses a
  branch that edits either changelog without deleting that project's
  fragments, naming the folder its fragment goes in. `aura changelog
  --project gateway` previews and writes the gateway's; `--check` without
  `--project` checks both. The harness's repo test checks both projects,
  and a gateway test (`aura-gateway-core`, `tests/it/changelog.rs`) checks
  the gateway's alone, for changes that only run the gateway's checks.

**CODEOWNERS.** `.github/CODEOWNERS` names `@real-n3o` (D7) for the
harness (`*`) and for `/gateway/`, one line each, so either can change
on its own.

**CI workflows** (billing-locked, but kept correct).
- Harness workflows (`ci.yml`, `invariants.yml`, `security.yml`) get
  `paths-ignore: ['gateway/**']`.
- A new `gateway.yml`, filtered on `paths: ['gateway/**']`, runs fmt,
  clippy, test and `cargo deny`/`audit` with
  `--manifest-path gateway/Cargo.toml`.
- `publish-ghcr.yml` and the Dockerfiles stay the harness's.

**Gateway deploy.**
- Render keeps deploying from `cypher-asi/aura-router` until D4.
- Then it is pointed at this repo, with Root Directory `gateway`, build
  `cargo build --release -p aura-gateway-server` and start
  `./target/release/aura-gateway`, using the same env vars.
- Until that switch, aura-router stays the source of truth for what is
  deployed, so its fixes must be re-synced (D3).

## 6. The PRs, in order

Each one lands through the queue and keeps main green. None touches the
files of the open PRs (#163 FEN6, #164 RUS207, #165 RUS197; RUS207's #159
is merged). Their files are under `crates/`, `changelog.d/` and
`docs/software-factory.md`.

1. **This plan** (`docs/monorepo.md`).
2. **Make room.**
   - Root `Cargo.toml` gets `exclude = ["gateway"]`.
   - The invariant and size checks skip `gateway/`.
   - Add `scripts/test-changed.sh` and `.aura/merge-queue.toml`.
   - Harness workflows get `paths-ignore`.
   - No gateway yet, so the harness is provably unchanged.
3. **Import aura-router with its history**, then **rename** it in a
   second commit of the same PR. The import commit stays a pure move, so
   `blame` shows the rename separately. This PR also brings
   `gateway/changelog.d/`, `gateway.yml` and CODEOWNERS (after D7).
4. **Per-project changelog fragments**, in `aura-exec-tools` and the
   `aura changelog` command.
5. **Harness client names**: `AURA_GATEWAY_*` with aliases, and the docs
   and UI. Only after D5.
6. **Split the gateway's 8 large files** and drop the size exemption,
   then fix its 5 warnings.
7. **Later, each after its decision:**
   - the Render switch (D4);
   - the axum 0.8 move and an optional join of the root workspace;
   - `harness/` (D1);
   - the repo rename (D2).

## 7. Safe defaults I'm taking

- The harness stays at the root, and the gateway is a separate workspace
  in `gateway/`.
- The import uses filter-repo plus an unrelated-histories merge. aura-router
  itself is not touched.
- `AUTH0_AUDIENCE` and the Render URL keep their values.
- The gateway is exempt from the size check until its files are split, and
  excluded from the harness invariants.
- No force-push, no repo rename, no archiving and no deploy change without
  you.

## 8. Risks

- **A drifting copy.** Commits to aura-router after the import don't reach
  `gateway/` by themselves. Freeze aura-router at the import (D3), or
  re-import the delta with the same filter-repo method until the Render
  switch.
- **Two lockfiles.** The harness and the gateway can drift on shared
  dependencies (axum is 0.7 against 0.8 today). That's acceptable while
  they are separate services; step 7 closes it.
- **Queue scope.** The test script relies on the queue's `--no-ff` trial
  merge. When there is no merge commit to diff against, it runs both test
  suites, so it fails safe.

## 9. Decisions needed

| | Question | Default if you just say "go" |
|---|---|---|
| D1 | Move the harness into `harness/`? | No; it stays at the root |
| D2 | Rename the GitHub repo (`cypher-asi/aura-harness` to, for example, `cypher-asi/aura`)? | Not now; ask later |
| D3 | aura-router after the import: freeze it (no more commits there), land or close PR #23 first, and archive it after the Render switch? | Land #23 there first, then freeze; don't archive until D4 |
| D4 | Point Render at this repo (`gateway/`), and when? | After step 3 lands; you or the Render owner do it |
| D5 | Harness env vars: `AURA_GATEWAY_URL`/`_JWT` with the old names as aliases, and the default URL left as is? | Yes; keep the aliases for at least one release |
| D6 | Rename `aura-node`'s `gateway` module (for example to `api`)? | No |
| D7 | Owners for CODEOWNERS (GitHub handles for `/gateway/` and for the harness)? | Needed; there is no default |
| D8 | Binary name `aura-gateway`, and crates `aura-gateway-{core,auth,proxy,server}`? | Yes |

### Decided (2026-11-29)

The user said "go" and took every default above. Two notes:

- **D3:** PR #23 stays open in aura-router. The import brings its branch
  (`codex/fix-kimi-thinking-replay`, commit `c1015b34`) into the gateway's
  history with a normal merge commit, keeping its author. The user closes
  #23. If it is merged in aura-router before the import, the import just
  brings `main`.
- **D7** had no default. The user named `@real-n3o` as owner of both the
  harness and `/gateway/`.

The Render switch, archiving aura-router and renaming the repo wait for
the user.

The workflow edits (`paths-ignore: ['gateway/**']` on the harness's
`ci.yml`, `invariants.yml`, `security.yml` and `publish-ghcr.yml`, and the
gateway's own `gateway.yml`) wait for the user too: the agents' GitHub
App has no `workflows` permission, so GitHub refuses any push that
changes `.github/workflows/`. CI is billing-locked meanwhile, so nothing
runs differently until then.

### Progress

Done, each through the merge queue:

- Steps 1 and 2: this plan and making room (#184), with
  `.aura/merge-queue.toml`, `scripts/queue-check.sh` and the exclusions.
- Step 3: the import (#183). aura-router `main` (`ebf0f18`) under
  `gateway/` by filter-repo, merged with `--allow-unrelated-histories`;
  the gateway's history merges #23's branch first. Then the rename (D8)
  and a rustfmt pass, each in a commit of its own, and
  `gateway/CHANGELOG.md` with `gateway/changelog.d/`.
- Step 4: changelog fragments per project (#226). `git_ship`, `aura
  changelog --project harness|gateway` and both projects' tests know each
  project's fragments and changelog.
- Step 5: the harness's `AURA_GATEWAY_URL` and `AURA_GATEWAY_JWT`, the
  `AURA_ROUTER_*` names kept as aliases (#231).
- Step 6: the gateway's files over 500 lines split into modules, moving
  code only, and the size check covering `gateway/` (#232).
- CODEOWNERS (D7): `@real-n3o` for the harness and `/gateway/`.

Left, each waiting for the user or for someone with the access:

- **The Render switch (D4).** Point the gateway's Render service at this
  repo (Root Directory `gateway`, build `cargo build --release -p
  aura-gateway-server`, start `./target/release/aura-gateway`, the same
  env vars). Until then Render deploys from aura-router.
- **Freeze and archive aura-router (D3).** Freeze it now, so it stops
  drifting from `gateway/`; re-sync any fix that lands there meanwhile.
  Archive it once Render deploys from here.
- **The repo rename (D2).** Not now; ask later.
- **The CI workflows.** `paths-ignore: ['gateway/**']` on the harness's
  `ci.yml`, `invariants.yml`, `security.yml` and `publish-ghcr.yml`, a
  `gateway.yml` of the gateway's own, and `eval-live.yml` passing its
  secret as `AURA_GATEWAY_JWT` (it still works as `AURA_ROUTER_JWT`).
  The agents' GitHub App can't push workflow changes, so a person with
  that permission makes them. CI is billing-locked meanwhile.
- **The axum 0.8 move.** The gateway is on axum 0.7 and the harness on
  0.8. Moving the gateway to 0.8 comes first; then joining it to the root
  workspace is optional.
- **The gateway's deprecated `aws_config::from_env`** in `s3.rs`. Its
  replacement changes the AWS config's defaults, so it needs a decision
  of its own, not a pure move.
