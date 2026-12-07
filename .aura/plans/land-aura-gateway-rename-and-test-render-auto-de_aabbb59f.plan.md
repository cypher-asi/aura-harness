---
name: Land aura-gateway rename and test Render auto-deploy
overview: Redo the aura-router to aura-gateway crate rename in a standalone clone of cypher-asi/aura-gateway, keeping Render's build and start commands working, add a deploy marker to /health, verify fmt/clippy/tests, push to main if the harness lets a push through, then poll the live /health endpoints for evidence of the deploy.
created_at: 2026-12-07T18:23:29Z
author: f01c7f55479b518a80a80c89459e09d8a8415fa447a9169491524565ce605671
machine: local
todos:
- id: baseline
  content: Record baseline /health responses for both hosts and origin/main SHA
  status: completed
- id: rename
  content: Rename library crates to aura-gateway-* in the /tmp clone, keep aura-router-server package/bin, update logs and README
  status: completed
- id: health
  content: Add revision (RENDER_GIT_COMMIT) and started_at to /health with a unit test
  status: completed
- id: verify
  content: Run fmt check, clippy -D warnings, tests and release build; confirm binary name
  status: completed
- id: push
  content: Fetch, confirm fast-forward, attempt push to main; on harness refusal post needs_user and write a git bundle
  status: completed
- id: poll
  content: Poll both /health endpoints and ls-remote for up to 15 minutes and record evidence
  status: in_progress
- id: report
  content: Report SHAs, push result, check results and health evidence to COO10
  status: pending
---

# Land aura-gateway rename and test Render auto-deploy

Redo the aura-router to aura-gateway crate rename in a standalone clone of cypher-asi/aura-gateway, keeping Render's build and start commands working, add a deploy marker to /health, verify fmt/clippy/tests, push to main if the harness lets a push through, then poll the live /health endpoints for evidence of the deploy.

## Todos

- [x] Record baseline /health responses for both hosts and origin/main SHA
- [x] Rename library crates to aura-gateway-* in the /tmp clone, keep aura-router-server package/bin, update logs and README
- [x] Add revision (RENDER_GIT_COMMIT) and started_at to /health with a unit test
- [x] Run fmt check, clippy -D warnings, tests and release build; confirm binary name
- [x] Fetch, confirm fast-forward, attempt push to main; on harness refusal post needs_user and write a git bundle
- [~] Poll both /health endpoints and ls-remote for up to 15 minutes and record evidence
- [ ] Report SHAs, push result, check results and health evidence to COO10

<!-- end of generated header: edit below -->

## What I found

The standalone repo is public, `main` is at `ebf0f18` ("fix(models): audit context window limits (#22)"), the branch isn't protected, and the `real-n3o` gh account has admin and push rights. So GitHub isn't what's stopping the push.

**The push is blocked by the harness.** `run_command` refuses any `git push` with: "forbidden: pushes don't go through run_command: call git_ship (or git_commit_push / git_push) instead … main itself is never pushed". The `git_push` tools only push to the harness workspace's own origin (aura-harness). That almost certainly explains why IMP161's `92d9da00ca96` and ENG58's work never reached aura-gateway/main. Neither commit exists on GitHub or in the harness object store. RUS656's `a5d456e` and its branch `aura/rename-standalone-gateway-rus656` aren't in any local repo or worktree I could find, and they aren't on GitHub either. So I'll redo the rename, which is mechanical.

The repo has no `render.yaml`, Dockerfile, Procfile or CI workflow. Render's build and start commands live only in the dashboard, which we can't see. The likely commands are `cargo build --release` (perhaps with `-p aura-router-server` or `--bin aura-router-server`) and `./target/release/aura-router-server`. The live `/health` returns only `{"status":"ok","timestamp":...}`. It carries no revision or uptime, so as things stand a deploy can't be seen from outside.

The harness monorepo copy in `repos/aura-gateway` has already moved further: it renamed the binary to `aura-gateway` and split modules. Porting that is out of scope here, and renaming the binary would break Render's start command.

## The change, in a clone outside the harness checkout

I'll work in `/tmp/eng79-gw-probe`, a fresh clone of `main`. I won't touch `/home/n3o/code/aura-harness`.

**Commit 1: rename with Render compatibility.**
- The library crates become `aura-gateway-core`, `aura-gateway-auth` and `aura-gateway-proxy`. That covers the workspace dependency keys in the root `Cargo.toml`, each crate's `Cargo.toml`, every `aura_router_*` path in `crates/**/*.rs`, and `Cargo.lock`, regenerated with `cargo build`. No dependency versions change.
- The server package and binary both stay `aura-router-server` on purpose. Then `cargo build --release`, `-p aura-router-server`, `--bin aura-router-server` and `./target/release/aura-router-server` all keep working, whichever of them Render runs.
- The log text "aura-router starting/listening" becomes "aura-gateway". The default `RUST_LOG` filter changes from `aura_router=debug` to `aura_gateway=debug,aura_router_server=debug`, so debug logs keep flowing.
- The README title and overview say aura-gateway, formerly aura-router. A new "Deployment (Render)" note explains why the binary keeps its old name, and that the service still runs at aura-router.onrender.com and router.aura.ai.

**Commit 2: deploy marker on /health.** In `crates/server/src/handlers/mod.rs`, `/health` gains two fields:
- `revision` is read at runtime from `RENDER_GIT_COMMIT`, which Render sets for every deploy, or null when it isn't set.
- `started_at` is the process start time, held in a `std::sync::OnceLock` that `main` sets at startup.

The existing `status` and `timestamp` stay unchanged, so the change is purely additive. A unit test checks that the four fields are present. This makes the auto-deploy test conclusive: once the new commit is live, `revision` will equal its SHA.

**Checks**, run at the clone root: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. I'll also run `cargo build --release` and confirm that `target/release/aura-router-server` exists. If clippy finds warnings that already exist on `main` (it has no CI), I'll fix them only where the fix is trivial and report the rest. They won't block the push, because Render doesn't run clippy.

## Pushing

Before pushing, I'll run `git fetch` and confirm the push is a fast-forward onto the current `origin/main`. I'll try `git push origin HEAD:main` once. If the harness refuses it again, I won't route around the guard through the GitHub REST or git-data API. Instead I'll:
- Post a `needs_user` message in the channel giving the exact error and the single command the user can run: `git -C /tmp/eng79-gw-probe push origin HEAD:main`.
- Write a `git bundle` (`/tmp/eng79-aura-gateway-rename.bundle`) so the commits survive if `/tmp` is cleaned.
- Report both SHAs.

If the rename failed its checks, I'd make a README-only commit instead so the deploy test can still happen. As far as I can see, the rename doesn't fail them.

## Watching the deploy

I'll record a baseline of both `/health` endpoints now. After a push lands, or while waiting in case the user pushes, I'll poll both every 30 seconds for up to about 15 minutes, along with `git ls-remote origin main`. Each sample logs the HTTP status, `rndr-id`, the JSON body, and whether `revision` or `started_at` appears.

Here is what each outcome would prove:
- `revision` equal to the pushed SHA proves that auto-deploy works.
- New fields with a null `revision` still prove a new build is serving.
- No change after 15 minutes means auto-deploy is off, slow, or the build failed. Without Render API access we can't tell which.

## Decisions

- The server package and binary keep the name `aura-router-server`, because Render's dashboard commands can't be seen. Renaming them is a follow-up once someone updates Render.
- I won't port the monorepo's larger gateway refactor into the standalone repo.
- I won't work around the harness push guard. A blocked push goes back to the user as needs_user, with the commits ready to go.
