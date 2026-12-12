# Mono-repo: aura-harness plus aura-gateway

Status: **the `repos/` layout is in place** (section 10): the harness is
in `repos/aura-harness/`, the gateway in `repos/aura-gateway/`, aura-db in
`repos/aura-db/`, zui (the UI component framework, 10.7a) in `repos/zui/`,
aura-api (the backend Aura API, 10.7c) in
`repos/aura-api/`, the aura.ai website (10.7d) in `repos/aura-website/`,
and the company docs in `docs/`. Billing is not here: it is zpay
(`cypher-asi/zpay`) at `https://zpay.zero.tech`, and the imported
z-billing copy is gone (10.7b). Sections 1 to 9 tell
how the gateway came in and still name it `gateway/`; read that as
`repos/aura-gateway/`. What is left waits for the user (Progress, and
10.9 to 10.11).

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
  them (`cargo tree --invert`, normal, build and dev edges). A script in
  the harness's `scripts/` is checked with the crates whose Rust files
  name it (a file under `scripts/<folder>/` by its folder), and checks
  nothing when none does. A change to what every crate builds with
  (root `Cargo.toml`, `Cargo.lock`, the toolchain, lint or cargo config,
  `workspace-hack/`, the queue config, or a file outside every crate)
  checks the whole workspace, and so does a `cargo tree` or `git grep`
  that fails. Docs, changelog fragments and plans alone check nothing in
  the harness.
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
| D1 | Move the harness into `harness/`? | No; it stays at the root. **Changed:** it moves into `repos/aura-harness/` (section 10) |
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
gateway's own `gateway.yml`) are in `.github/ci-workflows/`, waiting to
be installed (10.10). Agents' GitHub App tokens have no `workflows`
permission (repos/aura-harness/docs/cloud-isolation.md, step I8): a
person installs them with `scripts/install-ci-workflows.sh`, and the
merge queue, whose own token keeps it, lands the PR.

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

- **The `repos/` layout** (section 10): moved, in one PR of three
  commits (the `git mv`s by `.aura/move-to-repos.sh`, the fixes, the
  docs). Left from it: the CI workflows (10.10, one command) and the
  Render switch (10.9), for the user; then the shims go (10.12).

- **The Render switch (D4).** Point the gateway's Render service at this
  repo (Root Directory `gateway`, build `cargo build --release -p
  aura-gateway-server`, start `./target/release/aura-gateway`, the same
  env vars). Until then Render deploys from aura-router.
- **Freeze and archive aura-router (D3).** Freeze it now, so it stops
  drifting from `gateway/`; re-sync any fix that lands there meanwhile.
  Archive it once Render deploys from here.
- **The repo rename (D2).** Not now; ask later.
- **z-billing (10.7b).** Removed: billing is zpay (`cypher-asi/zpay`)
  at `https://zpay.zero.tech`, its own repo.
- **The CI workflows.** `paths-ignore: ['gateway/**']` on the harness's
  `ci.yml`, `invariants.yml`, `security.yml` and `publish-ghcr.yml`, a
  `gateway.yml` of the gateway's own, and `eval-live.yml` passing its
  secret as `AURA_GATEWAY_JWT` (it still works as `AURA_ROUTER_JWT`).
  They wait in `.github/ci-workflows/` to be installed (10.10) by a
  person: agents' tokens have no `workflows` permission (I8).
- **The axum 0.8 move.** The gateway is on axum 0.7 and the harness on
  0.8. Moving the gateway to 0.8 comes first; then joining it to the root
  workspace is optional.
- **The gateway's deprecated `aws_config::from_env`** in `s3.rs`. Its
  replacement changes the AWS config's defaults, so it needs a decision
  of its own, not a pure move.

## 10. The `repos/` layout (D1 changed)

Status: **moved.** The user changed D1: the harness
leaves the root too, and the top level holds the projects side by side.
This section replaces section 2's target layout. Sections 3 to 9 still
hold, with `gateway/` read as `repos/aura-gateway/`.

```
/
├── repos/
│   ├── aura-harness/   everything at the root today, but what is listed in 10.3
│   ├── aura-gateway/   today's gateway/
│   ├── aura-db/        new: the Postgres data layer (10.7)
│   ├── zui/            new: the UI component framework (10.7a)
│   ├── aura-api/       new: the backend Aura API (10.7c)
│   └── aura-website/   new: the aura.ai website, npm (10.7d)
├── docs/               company-wide docs
├── .aura/  .github/  .cursor/
├── .gitignore  README.md  rust-toolchain.toml
```

### 10.1 What moves where

| Today | After |
|---|---|
| `Cargo.toml`, `Cargo.lock`, `src/`, `crates/`, `tests/`, `workspace-hack/` | `repos/aura-harness/` |
| `evals/`, `scripts/` (but `queue-check.sh`), `changelog.d/`, `CHANGELOG.md` | `repos/aura-harness/` |
| `Dockerfile`, `Dockerfile.render`, `.dockerignore`, `.env.example` | `repos/aura-harness/` |
| `clippy.toml`, `deny.toml`, `.cargo/`, `.config/` (hakari) | `repos/aura-harness/` |
| `README.md` (the harness's) | `repos/aura-harness/README.md`; a new root `README.md` |
| `scripts/queue-check.sh` | `.aura/queue-check.sh`, next to `merge-queue.toml`: it serves every project |
| `gateway/` | `repos/aura-gateway/` |
| `docs/` | split, below |

**Docs.** The top-level `docs/` keeps what is about the company's way of
working across projects; the rest describes the harness and moves with
it.

- Stay in `docs/`: `monorepo.md` (this file), `software-factory.md` (how
  agents plan, build and ship in any project), and a new `docs/README.md`
  that indexes both and each project's docs.
- Move to `repos/aura-harness/docs/`: `architecture.md`, `invariants.md`,
  `api.md`, `cli.md`, `configuration.md`, `development.md`, `running.md`,
  `test.md`, `performance.md`, `run-traces.md`, `memory.md`,
  `integrations.md`, `agents.md`, `workflows.md`, `PROGRESS.md`,
  `merge-queue-runner.md` and `software-factory-review.md` (both describe
  the harness's implementation of the queue and the factory).
- `software-factory.md`'s links into those docs become
  `../repos/aura-harness/docs/...`.

### 10.2 One workspace per project, none at the root

Each project keeps its own Cargo workspace and `Cargo.lock`; there is no
`Cargo.toml` at the root. Why:

- Their dependencies differ on purpose: axum 0.7 in the gateway against
  0.8 in the harness, and the gateway's AWS SDK pinned for Rust 1.90.
  One root workspace means one lockfile, so it needs the axum move first.
- `workspace-hack` (hakari) is the harness's. In a shared workspace it
  would pull the gateway's features into every harness build.
- The projects deploy separately and the queue already checks them
  separately (`queue-check.sh`).

The cost: `cargo` run at the top fails ("could not find `Cargo.toml`"),
so every command runs in a project folder. The queue, the cloud builds,
the agents' prompts and the docs say `cd repos/<project>`. A root
workspace can come back with the axum 0.8 move.

### 10.3 What stays at the root

- `.git/`, `.github/` (workflows and `CODEOWNERS`), `.gitignore`.
  `.gitignore`'s patterns are mostly unanchored (`target/`, `*.log`)
  and keep working; the anchored ones (`/target/`, `/target-agent/`)
  become `repos/*/target/`, and `aura_data/`, `workspaces/` stay
  unanchored.
- `.aura/`: the hub reads `merge-queue.toml`, `plans/` and `tasks/` at the
  git top. `queue-check.sh` joins them.
- `.cursor/`: editors and the agents read project instructions from the
  opened folder, the git top. Its commands gain `cd repos/aura-harness`.
- `rust-toolchain.toml`: rustup looks in the current folder and its
  parents, so one file at the top pins every project's toolchain, as it
  does now (the gateway's `rust-version = "1.90"` is a floor, not a pin).
- A new `README.md`: what the mono-repo holds, where each project is, and
  how to build and test each.
- `docs/` (10.1).
- `CODEOWNERS` (#239) changes its gateway line to `/repos/aura-gateway/`
  and keeps `*` for everything else; `aura-db` gets a line when it
  arrives.

### 10.4 What breaks, and the fix

The harness moves as one unit, so every path relative to the harness's
own root stays right. What breaks is what is relative to the git top or
assumes a `Cargo.toml` there. All fixes below are in the move PR unless
marked **user** (a person with the access) or **later**.

**The merge queue.**

- `.aura/merge-queue.toml` is read at the git top
  (`aura-exec-merge-queue` `config.rs`, `CONFIG_PATH`): unchanged. Its
  commands become `bash .aura/queue-check.sh build` and `test`.
- `queue-check.sh` cds to its parent's parent and runs cargo there. After
  the move that is the git top, so it runs the harness's checks in
  `repos/aura-harness` and the gateway's in `repos/aura-gateway`
  (`GATEWAY_DIR`).
- Which projects an entry changes: `git diff --name-only` gives
  git-top paths. `^gateway/` becomes `^repos/aura-gateway/`, and the
  harness is `^repos/aura-harness/` plus `.aura/merge-queue.toml` and
  `.aura/queue-check.sh`, which run every project. Root `docs/`,
  `.github/`, `README.md` run nothing, as `docs/` does today.
- Per-crate selection: `members()` reads `cargo tree` and strips the
  harness root; `owner()` matches the changed files against those
  folders. The changed files get their `repos/aura-harness/` prefix
  stripped first (`git diff --relative=repos/aura-harness`); then
  `EVERY_CRATE`, `NO_CRATE` and `ROOT_PACKAGE` work as they are.
- `tests/it/queue_check.rs` (its 25 path fixtures) follows, and reaches
  the script as `../../.aura/queue-check.sh` from the harness root.
- The queue's check cache (`RepoPaths::check_cache`, passed as
  `CARGO_TARGET_DIR`) is an absolute path: unaffected, one cold build.

**Cloud machines** (#132, #136, #144, #213).

- `default_build_command` (`aura-engine-cloud`
  `snapshots/fingerprint.rs`) looks for `Cargo.toml` at the project's
  top. After the move it finds none and the snapshot build becomes
  `true`: machines would start with nothing built. Fix: when the top has
  none, run `cargo fetch && cargo test --workspace --no-run` in each
  `repos/*/` that has a `Cargo.toml`, and set this project's build and
  test commands in its settings explicitly.
- `FINGERPRINT_FILES` hashes the top's `Cargo.lock` and
  `rust-toolchain.toml`. After the move, a dependency change would no
  longer make a new snapshot. Fix: also hash `repos/*/Cargo.lock` (and
  the other lockfiles) by path.
- #132's shared build, #136's build from origin's target, #144's
  failed-build memory and #213's base keyed on the protocol key on the
  commit and the fingerprint, not on paths: nothing else changes. The
  first start after the move builds a new snapshot per size.
- `CARGO_TARGET_DIR=/workspace/target` (`machine_env.rs`) is absolute and
  shared by the projects' workspaces, which cargo allows: unchanged.
- `/workspace` is the clone's top (`WORKSPACE_DIR`) and stays so. Agents
  run cargo in `/workspace/repos/<project>`; the prompts say so.

**`refs/aura/base` and seeded files.** `git_tool/seed.rs` (`BASE_REF`)
and `aura-engine-cloud` `workspace.rs` work on git objects and git-top
paths, so they are unaffected. But a machine seeded with the hub's
uncommitted changes before the move would carry them at the old paths:
the hub commits or stashes its work before the cut-over (10.6).

**`git_ship` and changelog fragments** (#226).

- `changelog::Project`'s paths are git-top paths. The harness becomes
  `repos/aura-harness/changelog.d` and `repos/aura-harness/CHANGELOG.md`
  with root `repos/aura-harness`; the gateway becomes
  `repos/aura-gateway/...`; `aura-db` is added when it has a changelog.
  `of_path` sends files outside `repos/` (root docs, `.github/`,
  `.aura/`) to the harness, as today.
- The ship guard (`git_tool/fragments.rs`) and `aura changelog` use those
  paths and the git top: no other change.
- `tests/it/changelog_fragments.rs` joins the paths to
  `CARGO_MANIFEST_DIR`, which becomes the harness root. It must join
  them to the git top (`../..` from it). The gateway's own test reads its
  own folder: unchanged.
- The prompts and messages naming `changelog.d/` and
  `gateway/changelog.d/` (`FACTORY_RULES` in `aura-app`, `<cloud_git>` in
  `aura-node` `chat/turn.rs`, `git_tool/tools_ship.rs`, the
  `ChangelogEdited` error) and the asserts in their tests take the new
  paths.

**hakari and `workspace-hack`.** `.config/hakari.toml` and
`workspace-hack/` move together into the harness, and hakari runs in the
workspace's root: `cd repos/aura-harness && cargo hakari generate &&
cargo hakari manage-deps`. Only the docs and `.cursor/rules.md` change.

**`check_file_size.sh` and `check_invariants.sh`.**

- `check_file_size.sh` lists files with `git ls-files`, which only
  lists the current folder's: from the harness root it would stop
  covering the gateway. Fix: list from the top (`git ls-files
  --full-name -- ':(top)*.rs' ':(top,exclude)repos/aura-harness/evals/'`),
  so one run covers every project.
- `check_invariants.sh` runs `rg ... .` from the harness root, which is
  what it means: its `--glob '!gateway/**'` goes.

**Config files at the root today.**

- `rust-toolchain.toml`: stays at the top (10.3).
- `clippy.toml`: clippy looks in each crate's folder and its parents, so
  today the gateway uses the root one too. Moved into the harness, the
  gateway would fall back to clippy's defaults: the gateway gets a copy.
- `deny.toml`, `.cargo/audit.toml`, `.config/`: read from the workspace
  root, so they move with the harness. The gateway has its own
  `.cargo/config.toml` already.
- `.dockerignore` goes with the Dockerfiles; `.env.example` with the
  harness.

**Dockerfiles and Render.**

- `Dockerfile` and `Dockerfile.render` copy root paths (`Cargo.toml`,
  `src/`, `crates/`, `workspace-hack/`). Moved into the harness and built
  with `repos/aura-harness` as the context, those lines stay as they are.
- **User:** the gateway's Render switch (D4) points at
  `repos/aura-gateway` instead of `gateway`, so it is best done after
  the move, once. (The harness's Render service was retired on
  2026-12-10; see D18.)

**CI workflows** (installed from `.github/ci-workflows/`, 10.10).

- `ci.yml`, `invariants.yml`, `security.yml`, `eval-live.yml`:
  `defaults.run.working-directory: repos/aura-harness`, `paths` filters
  on `repos/aura-harness/**` (and the root files that affect it), and
  `eval-live.yml`'s secret passed as `AURA_GATEWAY_JWT`.
- `publish-ghcr.yml`: `context: repos/aura-harness`, `file:
  repos/aura-harness/Dockerfile`.
- A new `gateway.yml` with `working-directory: repos/aura-gateway`.
- CI is billing-locked, so nothing fails at once; the edits land right
  after the move.

**Paths in code and tests.**

- Relative to the harness root, so unaffected: the 28
  `CARGO_MANIFEST_DIR` uses (`snapshots/cloud_build.rs` reaching
  `scripts/build-cloud-binary.sh`, `renderer/bench.rs`,
  `cloud_live.rs`), the `include_str!`s (built-in skills from
  `aura-engine-registry/skills/`, `continuity_eval`'s `evals/` file),
  and the root package's `tests/it/` (layer, config and prompt
  boundaries, `config_doc`, `eval_suite`).
- Relative to the git top, so fixed above: the queue's paths, the
  changelog paths and the snapshot default.
- Relative to the hub's working folder: BENCH's records
  (`aura-app` `event_loop/mod.rs`, `current_dir().join("aura_data")`).
  Run from `repos/aura-harness`, the hub would start with an empty bench
  history. The cut-over moves `aura_data/` with it; **later**, it moves
  under `AURA_HOME` like everything else.

**Skills and agent definitions** (#149, #172). Built-in skills and agents
compile in from the registry crate (`include_str!`, relative: unaffected;
`scripts/gen_bundled_skills.py` finds the crate from its own file). User
and agent skills live under `~/.aura/`. A project's own skills folder is
`{workspace}/skills/` (`aura-context-skills` `loader.rs`), the workspace
being the git top; this repo has none. No change.

**The user's checkout.** `cargo run` at the top stops working: run it in
`repos/aura-harness`. The old `target/` at the top is left unused (move
it into `repos/aura-harness/` to keep the build). This project's settings
in Aura (build and test commands) get `cd repos/aura-harness && ...`.
IDE run configurations and links to files on GitHub break: GitHub
doesn't redirect moved file paths.

### 10.4a Shims at the old paths

The queue and CI call their scripts by path from the repo's top, and
their commands live in the target branch's config, the project's
settings in Aura and the workflows, not in the moved tree. So the move
leaves one-line hand-offs at the old paths, each `exec`ing the moved
script with the same arguments:

| Old path | Hands on to |
|---|---|
| `scripts/queue-check.sh` | `.aura/queue-check.sh` (every project's check) |
| `scripts/check_file_size.sh` | `repos/aura-harness/scripts/check_file_size.sh` |
| `scripts/check_invariants.sh` | `repos/aura-harness/scripts/check_invariants.sh` |
| `scripts/eval-live.sh` | `repos/aura-harness/scripts/eval-live.sh` |

`.aura/queue-check.sh` reads which files changed from git at the top, so
through the shim it still picks the checks of each of the three
projects under `repos/`. A change to the shims alone runs no check.
They can go once `.aura/merge-queue.toml` (which names
`.aura/queue-check.sh` from the move on), the project's build and test
commands in Aura and the CI workflows (10.10) name the new paths; 10.12
is that PR, ready.

### 10.5 History

The move PR has three commits, and lands with a merge commit, never
squashed (the queue merges `--no-ff`):

1. **Only `git mv`**, no content change: every file is a 100% rename, so
   `git log --follow` and `blame` follow it. The moves are a script
   (`.aura/move-to-repos.sh`, in the PR) so they can be re-run on a fresh
   `main` at the cut-over.
2. **The fixes** in 10.4: scripts, the queue, the cloud defaults, the
   changelog paths, prompts and tests.
3. **Docs**: the new root `README.md` and `docs/README.md`, the docs
   split's links, CODEOWNERS.

About 4,900 files are renamed: anyone merging across the move sets
`git config merge.renameLimit 10000` once, or git gives up detecting
renames.

### 10.6 The cut-over

The move conflicts with nearly every open branch, so it lands once, at a
quiet moment:

1. Announce it in the channel with a time. Agents ship what they can
   before it.
2. COO2 holds the queue (`queue_hold`). Entries under test finish; the
   rest wait.
3. The hub commits or stashes its uncommitted work (seeding, 10.4).
4. Re-run commit 1's script on the latest `main`, rebase commits 2 and 3
   onto it, and run both projects' checks (`.aura/queue-check.sh`).
5. Land it with the queue's own merge, resume the queue.
6. The user: the CI workflows and this project's build and test
   commands in Aura.

**Following it** (landed as #277, `74c32ee8`). A branch from before the
move:

1. `git fetch origin && git merge origin/main`. Git's rename detection
   carries edits of moved files to their new paths, and since #253 every
   merge the queue and `git_ship` make carries a file the branch added in
   a folder that moved (`merge.directoryRenames`, a rename limit of
   20000). For a merge by hand, add `-c merge.directoryRenames=true -c
   merge.renameLimit=20000`.
2. Look for files left at the old places: `git ls-files | grep -vE
   '^(repos|docs|scripts|\.aura|\.github|\.cursor)/|^README.md$|^rust-toolchain.toml$|^\.gitignore$'`.
   Git doesn't move a file added in a folder that moved from the top of
   the repo (`crates/` into `repos/aura-harness/`), so a merge by hand can
   leave one there; `git mv` it under `repos/aura-harness/`. The queue and
   `git_ship` do this themselves (`moved_roots`): a file a
   branch added under a top-level folder the target moved whole follows
   it into the merge commit.
3. Run `cargo` from the project's folder: `cd repos/aura-harness` (or
   `repos/aura-gateway`, `repos/aura-db`). There is no workspace at the
   top. The harness's scripts are in `repos/aura-harness/scripts/`; the
   old `scripts/*.sh` paths are hand-offs (10.4a).
4. Changelog fragments go in the project's `repos/<project>/changelog.d/`.
5. Ship as usual. A branch that still adds `crates/...` at the top gets
   it moved on its merge; one that edits a path both sides moved
   resolves as any conflict.

Entries waiting in the queue are merged with the new `main` by the queue
when they run, the same way. Cloud workspaces pick up the move on their
next pull; `/workspace/target` stays warm, and the next start builds new
snapshots.

### 10.7 `aura-db`

`aura-db` is a new project, not an import: the Postgres data layer
(RUS205), with its crates, schema, `sqlx` migrations and local dev setup.

- **After the move** it is `repos/aura-db/`, a Cargo workspace of its own
  with its own `Cargo.lock` (D9). It is a library: the harness depends on
  it by path, `aura-db = { path = "../aura-db/crates/aura-db" }` in
  `repos/aura-harness`. Cargo allows a path dependency on another
  workspace's crate; the harness's lockfile resolves it for the
  harness's builds.
- **Its rules**, so it stays a separate project:
  - it depends on no harness crate (it takes its database URL as a
    parameter; the harness reads `DATABASE_URL` through `aura-config` and
    passes it), and not on `workspace-hack`;
  - its migrations and `.sqlx/` offline data live in its own folder, so
    `sqlx::migrate!()` and `query!` find them wherever it moves;
  - it builds and tests with no running Postgres (`SQLX_OFFLINE=true`;
    tests that need a database run only when `DATABASE_URL` is set), as
    the queue and cloud machines have none.
- **It was a harness member** at `crates/store/aura-db` (#245) until the
  move, which made it its own project (RUS205's list):
  `repos/aura-db/crates/aura-db` with its `migrations/`, its local
  Postgres in `repos/aura-db/dev-postgres/`, a `[workspace]` of its own
  with its own `Cargo.lock` and `clippy.toml`, its dependencies written
  out at the harness's resolved versions, out of the harness's `members`
  and `workspace-hack`, and `aura-cli`, `aura-app` and `aura-store-shadow`
  depending on it by path (`../../../../aura-db/crates/aura-db`).
- **The queue** runs its own checks in `repos/aura-db` and the harness's
  with them, as the harness uses it; a check that runs aura-db's tests
  gets a throwaway Postgres (`.aura/queue-postgres.sh`). Its changelog is
  `repos/aura-db/changelog.d/`, and CODEOWNERS names
  `/repos/aura-db/`.

### 10.7a `zui`

`zui` is the UI component framework the desktop app and the terminal UI
draw through (`repos/zui/docs/design.md`): components, a style system
with tokens and themes, one motion model, shared behaviors, layout, a
display list and the standard components (`zui::kit`).

- It is `repos/zui/`, one crate (`zui`) that is its own workspace root,
  with its own `Cargo.lock`, `clippy.toml` and changelog, as aura-db is.
- It uses only the standard library and no harness crate or
  `workspace-hack`, so another project can use it alone; a test in it
  checks its manifest. The harness depends on it by path
  (`../../../../zui`), never the other way.
- **The queue** checks a change there with `cargo fmt --check` and zui's
  own build or test, and, once the harness's `Cargo.lock` lists `zui`,
  the harness crates that depend on it (`.aura/queue-check.sh`). Its
  changelog is `repos/zui/changelog.d/` (`aura changelog --project zui`),
  and CODEOWNERS names `/repos/zui/`.

### 10.7b `z-billing`

**Removed 2026-12-11.** `repos/z-billing`, its CI workflow, its
merge-queue check and its CODEOWNERS line are gone. Billing is zpay,
the successor kept in its own repo (`cypher-asi/zpay`) and served at
`https://zpay.zero.tech`; the gateway calls it there (`ZPAY_URL`,
`ZPAY_API_KEY`). What follows is how it was imported.

`z-billing` is `cypher-asi/z-billing`, AURA's credit billing service,
imported with its history and its name (the user's decision: no rename
of the folder, the crates or anything else). The gateway calls it on
every model call to check a balance and debit credits
(`Z_BILLING_URL`, `Z_BILLING_API_KEY`); the Profile app's Billing
section and its subscribe and cancel actions build on it.

| | |
|---|---|
| Source | `cypher-asi/z-billing`, `master` at `6015af2` (93 commits), imported 2026-12-06. Upstream's default branch is `master`; its `codex/*` branches and open PRs stay there |
| Language and build | Rust 2021 only: one Cargo workspace with its own `Cargo.lock`, about 17k lines. axum **0.7**, sqlx 0.8 (Postgres, no `query!` macros), rocksdb 0.22, reqwest 0.12, jsonwebtoken 9 |
| Crates | `z-billing-core` (accounts, plans, subscriptions, credits, usage events, the LLM rate cards), `z-billing-store` (the `Store` trait; Postgres and RocksDB backends, sqlx migrations), `z-billing-service` (the HTTP API, binary `z-billing-service`; Stripe, Lago, Mixpanel, the Anthropic cost sync), `z-billing-client` (the client other services use), `z-billing-lago` (Lago deployment through Docker Compose) |
| Plans | Mortal (free), Pro ($20/month), Crusader ($60), Sage ($200), plus legacy aliases; 1 Z credit = $0.01 |
| APIs | `/v1/accounts`, `/v1/credits/*` (balance, transactions, purchase, auto-refill, grants), `/v1/subscriptions/{checkout,portal,me}`, `/v1/payments`, `/v1/usage{,/batch,/quote,/check}` (services), `/api/subscriptions/{zero-pro,status,cancel}`, `/webhooks/{stripe,lago}`, `/ws/balance`, `/health` |
| Auth | User JWTs (RS256 through JWKS, or HS256 with `AUTH_COOKIE_SECRET`); services with `X-API-Key` (`SERVICE_API_KEY`); admin with `X-Admin-Key` |
| Config | Environment only; see `repos/z-billing/README.md`. Running it needs `DATABASE_URL` (or the RocksDB `DATA_DIR`) and `SERVICE_API_KEY`; Stripe, Lago, Mixpanel, zos and the Anthropic admin key are optional |
| Deploy | Render (`LISTEN_ADDR=0.0.0.0:10000`), from `cypher-asi/z-billing`, until the user switches it |

**How it came in**, as the gateway did (section 4): a fresh clone of
`master`, `git filter-repo --to-subdirectory-filter repos/z-billing`,
merged with `--allow-unrelated-histories` as a normal merge commit. (The
first rewrite put it under `repos/aura-billing`; a commit of `git mv`s
alone, every file a 100% rename, moved it to `repos/z-billing`, so
`git log --follow` reaches z-billing's commits.) Then,
each in a commit of its own: `cargo fmt`, `cargo clippy --fix`, and the
changes that get the gates passing:

- **Names kept.** The crates stay `z-billing-*` and the binary
  `z-billing-service`: the Render service and the gateway's `Z_BILLING_*`
  settings name them, and the user decided against a rename like the
  gateway's (D8).
- **`--all-features` everywhere** (the queue, CI, by hand). Its HTTP
  tests sign in through a bypass compiled only with the `test-auth`
  feature, and its integration tests need the `rocksdb-backend` feature
  (they don't build without it). `.cursor/rules.md` 1.6 would compile
  test helpers in always, which for an auth bypass is wrong. The review
  decides.
- **No `clippy.toml` yet.** The workspace turns on `clippy::pedantic`; the
  repo's 50-line limit on top would fail dozens of functions, so it keeps
  clippy's default of 100 until the review. The few functions over 100
  lines carry an `allow` with a reason.
- **MSRV** `rust-version = "1.91.0"`, inherited by every crate (it was an
  unused `1.75`; `Duration::from_hours` needs 1.91), and the unused
  dependencies dropped (the client's `z-billing-core` and `chrono`, the
  service's `futures`).
- Files over 500 lines split into modules, moving code only; the
  remaining clippy warnings fixed (docs, `#[ignore]` reasons, the rest as
  clippy suggests); three usage tests expect the long-context price their
  1M-token requests now get.

**What needs secrets or services.** Stripe's tests (`#[ignore]`, they
need keys) and `live_api` (`#[ignore]`, against a running service) don't
run in the queue; nothing tests `PgStore` against a live Postgres yet.
RocksDB builds from source and needs clang, which the queue's machines
have. The README names a `.env.example` and a `docs/api.md` that
z-billing never had.

**The queue** checks a change there with `cargo fmt --check` and its own
build or test (`.aura/queue-check.sh`), plain since the review (no
features are left), and gives its test check the throwaway Postgres for
the store's live tests; no other project builds with it. Its changelog is `repos/z-billing/changelog.d/`
(`aura changelog --project z-billing`), CODEOWNERS names
`/repos/z-billing/`, and `.github/ci-workflows/z-billing.yml` is its
CI (10.10).

**Decided** (the user and COO2, 2026-12-06):

- The folder is `repos/z-billing`: the user kept the project's name.
- The crates and the binary keep their `z-billing-*` names; the Render
  service and the gateway's `Z_BILLING_*` settings use them.
- Left to the review that follows the import, not done here: the
  repo's 50-line function limit (`clippy.toml`), the `test-auth` login
  bypass, the missing `.env.example` and `docs/api.md`, and tests of
  `PgStore` against a live Postgres.

**The review** (RUS612, 2026-12-06) settled what the import left open:

- **The `test-auth` bypass is deleted**, not hidden behind a feature: the
  tests sign real HS256 tokens with a test `AUTH_COOKIE_SECRET`, so no
  build can reach a bypass.
- **The RocksDB backend is removed.** Production runs on Postgres; the
  tests use an in-memory `MemoryStore`. Plain `cargo test` builds and runs
  every test, and nothing needs clang.
- **The credit paths are race-free.** The `Store` trait is async, and each
  balance change is one Postgres transaction under the account's row lock
  (grants through guards). Webhooks are claimed before they're handled.
  `docs/api.md`, "Changes in this review", lists the behaviour changes.
- **`clippy.toml` sets the 50-line limit**, with `unwrap_used`,
  `expect_used` and `too_many_lines` on for the workspace and no
  `too_many_lines` allow left. Each crate's integration tests are one
  `tests/it/` binary.
- **`PgStore` is tested against a real Postgres**:
  `crates/z-billing-store/tests/it` runs on `Z_BILLING_TEST_DATABASE_URL`,
  else `AURA_DB_TEST_URL` (the queue's throwaway Postgres), and skips
  without one. The queue (`.aura/queue-check.sh`) and CI
  (`.github/ci-workflows/z-billing.yml`, a `postgres:17` service) give it
  a Postgres, and neither passes `--all-features` any more.
- `.env.example` and `docs/api.md` now exist.

The three items the review left open were closed by RUS621 (2026-12-06;
`repos/z-billing/docs/api.md`, "Changes after the review"):

- **Auto-refill charges once per refill across instances.** The refill
  is claimed under the account's row lock before the card is charged
  (migration `0006_auto_refill_claims.sql`), and the charge carries a
  Stripe `Idempotency-Key` per refill. An unknown outcome keeps its key
  for the retry, and a paid refill is credited once.
- **`CORS_ORIGINS` is validated.** Unset, it still allows any origin but
  warns at startup; the user sets the real list when Render moves here.
- **Settings edits are row-locked.** Handlers change an account through
  `Store::edit_account`, which applies the edit to the locked row and
  writes only the profile fields, never the balance, so a webhook and a
  user change at once keep each other.

Still open: Render builds from `cypher-asi/z-billing`; if its build
passes `--features rocksdb-backend`, that flag has to go when it moves
here.

### 10.7c `aura-api`

`aura-api` is the backend Aura API, a hosted service (binary
`aura-api`): it holds the server-side env and config (database, Resend,
Blob, gateway, auth), checks the caller's zOS sign-in through
aura-gateway's `GET /v1/auth/me`, serves database requests through
aura-db, and keeps the desktop app's chat uploads in the private Blob
store (`PUT`/`GET /v1/uploads/{upload_id}/{name}`). Devices hold no
database or Blob credential. It replaces the backend
part of PR #791 (the `aura-account` "directory"), and is named aura-api
so it is never confused with the desktop app's "hub". It is not
deployed yet.

- It is `repos/aura-api/`, a Cargo workspace of its own (one crate,
  `crates/aura-api`) with its own `Cargo.lock`, `clippy.toml`,
  `changelog.d/` and `CHANGELOG.md`, as aura-db is.
- It depends on aura-db by path
  (`aura-db = { path = "../aura-db/crates/aura-db" }` in its workspace
  `Cargo.toml`) and on no
  harness crate or `workspace-hack`; no other project builds with it.
- It builds and tests with no running Postgres (`SQLX_OFFLINE=true` is
  harmless: aura-db uses no `query!` macros).
- **The queue** checks a change there, or to aura-db's code, with
  `cargo fmt --check`, clippy with `-D warnings` and aura-api's own build
  or test, all under `SQLX_OFFLINE=true` (`.aura/queue-check.sh`); it
  starts no Postgres for it. Its changelog is `repos/aura-api/changelog.d/`
  (`aura changelog --project aura-api`), CODEOWNERS names
  `/repos/aura-api/`, and `.github/ci-workflows/aura-api.yml` is its CI
  (10.10).
### 10.7d `aura-website`

`aura-website` is the aura.ai website, a new project (FEN23): a
React 19 and TypeScript single page built with Vite, its state in a
zustand store, styled from the Aura style guide
(`repos/zui/docs/styleguide.md`; `repos/aura-website/README.md`
has how to run it and the choices made).

- It is `repos/aura-website/`, an npm project with its own
  `package-lock.json`, not a Cargo workspace. No other project builds
  with it, and it uses none of theirs.
- **The queue** checks a change there with npm (`.aura/queue-check.sh`):
  `npm ci`, then `npm run typecheck`, `npm run lint` and `npm run build`
  in the build check and `npm test` in the test check. A machine without
  npm skips it with a note, leaving it to CI, so the queue never holds on
  a missing Node. CI runs the same steps in
  `.github/ci-workflows/website.yml`, and CODEOWNERS names
  `/repos/aura-website/`.
- **Its changelog**: the changelog tool counts a folder under `repos/`
  it doesn't know as the harness's, so the website's entries go in
  `repos/aura-harness/changelog.d/` until it is registered as a project
  of its own (`aura-exec-merge-queue`'s `changelog/project.rs`).
- **Hosting** is not set up: `npm run build` writes a static site to
  `dist/` that any static host serves. Pointing aura.ai at one is the
  user's call.

### 10.8 Decided (COO2, for the user)

The user handed the open decisions to COO2, who settled them:

| | Decision |
|---|---|
| D1 | Move to `repos/{aura-harness,aura-gateway,aura-db}` plus a top-level `docs/` |
| D2 | No repo rename for now. Revisit once the move settles; `cypher-asi/aura` fits the layout |
| D3 | Freeze aura-router now (no new work there); archive it once Render deploys from here |
| D4 | Switch Render to `repos/aura-gateway/` in this repo after the move lands (10.9). The user does the dashboard step |
| D9 | Each project keeps its own Cargo workspace; no root workspace. `aura-db` is a library the harness depends on by path |
| D10 | Top-level `docs/` keeps `monorepo.md`, `software-factory.md` and an index; the rest moves with the harness (10.1) |
| D11 | COO2 holds the queue for the move PR when it is ready (10.6) |
| D12 | The CI workflows are installed from `.github/ci-workflows/` (10.10), by a person with `scripts/install-ci-workflows.sh` and landed by the merge queue (agents' tokens lost `workflows` with I8 of repos/aura-harness/docs/cloud-isolation.md), and the user makes the Render switch (10.9) after the move |
| D13 | BENCH's `aura_data/` moves into `repos/aura-harness/` at the cut-over |
| D14 | `rust-toolchain.toml` stays at the top; the gateway gets a copy of `clippy.toml` |
| D15 | `aura-db` is a new project. Until the move it is the harness member `crates/store/aura-db` (#245); the move makes it `repos/aura-db/`, a workspace of its own the harness depends on by path (10.7) |
| D16 | The harness depends on `aura-db` by path, never the other way; `aura-db` uses no harness crate and no `workspace-hack` |
| D17 | The `aws_config` replacement lands before the move; axum 0.8 after it |
| D18 | The harness has no Render service: the one that deployed `Dockerfile.render` was retired on 2026-12-10 with that file and `publish-ghcr.yml` (10.10) |
| D19 | `.cursor/`, `.aura/` and `.github/` stay at the top; their paths gain `repos/<project>/` in the move PR |
| D20 | The PR title on a QUEUE entry: the branch slug until the queue records PR titles (a follow-up) |
| axum | The gateway moves to axum 0.8 after the move, in a PR of its own |
| AWS | `aws_config::from_env()` becomes `aws_config::defaults(BehaviorVersion::latest())`, the documented replacement, in a small PR of its own with tests that show the same config |

**Risks.**

- Every open branch merges across about 4,900 renames. Git handles it
  with the rename limit raised, but a branch that edits the scripts or
  prompts commit 2 edits gets conflicts its agent must resolve.
- External links break: GitHub URLs to files, other repos' references
  (aura-os, docs) and anyone's scripts that call paths here.
- Until the CI workflows are installed (10.10) they run at the top and fail. They
  are billing-locked, so nobody sees it, but they must be in before CI
  is turned back on.

### 10.9 The Render switch (user, after the move)

In the Render dashboard, on the gateway's service (the one serving
`https://aura-router.onrender.com`), **Settings**:

| Setting | Value |
|---|---|
| Repository | `cypher-asi/aura-harness` (was `cypher-asi/aura-router`) |
| Branch | `main` |
| Root Directory | `repos/aura-gateway` |
| Runtime | Rust, as now |
| Build Command | `cargo build --release -p aura-gateway-server` |
| Start Command | `./target/release/aura-gateway` |
| Auto-Deploy | On commit |
| Build Filters, included paths | `repos/aura-gateway/**` and `rust-toolchain.toml` |
| Environment | unchanged: every variable stays as it is (`PORT` comes from Render) |

The Root Directory is also the working folder, so the default
`assets/watermark.png` is found as before. Then:

1. **Manual Deploy → Deploy latest commit**, and watch the build log
   (the first build is cold, several minutes).
2. Check `https://aura-router.onrender.com/health` and one generation
   through the harness.
3. If it fails: set Repository back to `cypher-asi/aura-router`, Root
   Directory empty, and deploy; aura-router's frozen `main` is the same
   code.
4. Once it has served for a day: archive `cypher-asi/aura-router`
   (Settings → Archive) with a README line pointing here.

### 10.10 CI workflows: one command

The finished workflows live in `.github/ci-workflows/`. They were kept
there because agents' GitHub App tokens had no `workflows` permission,
and GitHub refuses a push that changes `.github/workflows/` without it.
Since 2026-12-08 the hub asks for it on every mint, with no setting (each
token mint logs `workflows_effective="write"`), so
an agent installs them like any change: copy each
`.github/ci-workflows/*.yml` to `.github/workflows/` and ship it through
the merge queue. A person can instead run one command with their own
git. From an up-to-date checkout of this repo:

```sh
bash scripts/install-ci-workflows.sh
```

It fetches `main`, writes each `.github/ci-workflows/*.yml` to
`.github/workflows/` on a branch `install-ci-workflows`, shows the diff
and asks `Commit and push to origin/install-ci-workflows? [y/N]`. On
`y` it commits as you, pushes the branch and opens the PR with `gh`
when `gh` is logged in; else it prints the `gh pr create` command and
the compare link. Merge that PR as any other.

- **It never pushes `main`.** It pushes only
  `<commit>:refs/heads/install-ci-workflows` and refuses a branch named
  `main`, `master` or the base. It works in a throwaway index, so your
  checkout, its branch and any local changes are untouched.
- **It is safe to run twice.** When `main` already has the workflows it
  says so and changes nothing; when the branch has them it commits
  nothing and only shows or opens the PR. After a template changes it
  adds one commit to the existing branch, never a force-push.
- **Options:** `--yes` skips the question, `--no-pr` only prints the PR
  command, `--branch`, `--base` and `--remote` name others.
- **Over HTTPS** GitHub asks for the `workflow` scope to push workflow
  files: `gh auth refresh -s workflow`, then run it again. SSH needs
  nothing more.

To change a workflow later, an agent edits `.github/ci-workflows/` and
you run the command again. Each workflow runs its project from its
folder and only when that project changes (`paths`, with
`!repos/*/changelog.d/**` as the ignore: GitHub takes no `paths-ignore`
next to `paths`, and the harness compiles some `.md` files, so Markdown
as a whole can't be ignored):

| Workflow | Runs from | Runs when these change |
|---|---|---|
| `ci.yml` | `repos/aura-harness`; its MSRV job runs `cargo +1.91.0` | the harness, `repos/aura-db` and `repos/zui` (used by path), `rust-toolchain.toml` |
| `invariants.yml` | the harness; the file-size job from the top, as it covers every project | `repos/**` |
| `security.yml` | the harness's manifest, lockfile and `deny.toml` | those files and aura-db's manifests; plus weekly |
| `eval-live.yml` | the harness, `AURA_GATEWAY_JWT` from the `AURA_ROUTER_JWT` secret | run by hand only |
| `gateway.yml` (new) | `repos/aura-gateway`; fmt, clippy with `-D warnings`, and tests | the gateway, the toolchain |
| `aura-db.yml` (new) | `repos/aura-db`, `SQLX_OFFLINE=true`; live tests skip without `AURA_DB_TEST_URL` | aura-db, the toolchain |
| `zui.yml` (new) | `repos/zui`; fmt, clippy with `-D warnings`, and tests | zui, the toolchain |
| `aura-api.yml` (new) | `repos/aura-api`, `SQLX_OFFLINE=true`; fmt, clippy with `-D warnings`, and tests | aura-api, aura-db (used by path), the toolchain |
| `website.yml` (new) | `repos/aura-website`; `npm ci`, typecheck, lint, build and test on Node 24 | the website |

Each workflow also runs when its own file changes, and each installs
the compiler the top's `rust-toolchain.toml` pins (`rustup toolchain
install`, run from the top), the one the merge queue builds and lints
with, so a new Rust release changes nothing until the pin is bumped. The harness's
`Dockerfile` builds from the repo's top, not `repos/aura-harness` as D18
first said: it needs the top's `rust-toolchain.toml`, `repos/aura-db`
and `repos/zui`, which the harness uses by path. Its builder copies
those in the repo's layout, and `Dockerfile.dockerignore` keeps the
context to them. Build it by hand with
`docker build -f repos/aura-harness/Dockerfile -t aura .` from the top.

No workflow builds or publishes a harness image. The Render-hosted
harness, its `Dockerfile.render` and the `publish-ghcr.yml` that pushed
`ghcr.io/cypher-asi/aura-harness` and called Render's deploy hook were
retired on 2026-12-10; cloud nodes run on boxd machines with the binary
from `repos/aura-harness/scripts/build-cloud-binary.sh`. A workflow
removed from `.github/ci-workflows/` must be deleted from
`.github/workflows/` by hand too: the install script leaves workflows
with no template as they are.

Once the workflows are on `main`, the root shims (10.4a) can go: see
10.12.

### 10.11 The PRs, in order

1. **The `aws_config` replacement** (gateway, small, any time): its own
   PR, with tests that the config is the same.
2. **The move** (10.5), with the queue held (10.6). Its three commits:
   the `git mv`s, the fixes, the docs and CODEOWNERS.
3. **Right after:** the workflows (10.10, an agent through the queue or
   the user with `bash scripts/install-ci-workflows.sh`), then the user's
   Render switch (10.9); then aura-router is archived.
4. **`aura-db` as a project** (10.7), if RUS205's crate was not yet one.
5. **axum 0.8 in the gateway**, a PR of its own.
6. **The root shims removed** (10.12), once the workflows are on `main`.

### 10.12 Follow-up: remove the root shims (ready, after 10.10)

The hand-offs in `scripts/` (10.4a) stay only while something names the
old paths. When all of these hold, they can go:

- the workflows on `main` are the ones from 10.10 (a run of
  `bash scripts/install-ci-workflows.sh` says "already on origin/main");
- `main`'s `.aura/merge-queue.toml` names `.aura/queue-check.sh` (it
  does since the move);
- the project's build and test commands in Aura name
  `.aura/queue-check.sh` or `cd repos/<project> && ...`, not
  `scripts/queue-check.sh`.

The PR, for any agent once the user confirms the last point:

1. Delete `scripts/queue-check.sh`, `scripts/check_file_size.sh`,
   `scripts/check_invariants.sh` and `scripts/eval-live.sh`. Keep
   `scripts/install-ci-workflows.sh`.
2. In `repos/aura-harness/crates/exec/aura-exec-merge-queue/src/failure.rs`,
   the rerun hint names `bash scripts/queue-check.sh test`: make it
   `bash .aura/queue-check.sh test`, with its test.
3. In `.aura/queue-check.sh`, `TOP_NO_CRATE`'s `scripts/[^/]*\.sh$` stays,
   so the install script still runs no check.
4. Replace 10.4a's table with one line saying the shims were removed,
   and drop "the old `scripts/*.sh` paths are hand-offs" from 10.6.
5. Search for leftovers: `git grep -nE 'bash scripts/(queue-check|check_file_size|check_invariants|eval-live)'`
   outside `.aura/plans/` and the changelogs; each should name the new
   path.
