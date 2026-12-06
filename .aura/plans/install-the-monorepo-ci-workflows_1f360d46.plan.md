---
name: Install the monorepo CI workflows
overview: GitHub CI fails because the live workflows in .github/workflows/ still run cargo from the repo top, which has no Cargo.toml since the repos/ move; install the already-fixed templates from .github/ci-workflows/, or, if the agents' GitHub App can't push workflow files, hand the user the one command that does.
created_at: 2026-12-05T02:30:05Z
author: 96aad251e48b6d4bee70ddee30afe0b4ea44347537f24147a2e2ec904df5ee9b
model: claude/claude-opus-5-5
machine: aura-eng26-96aa
todos:
- id: branch
  content: Start a fresh task branch with git_start_task
  status: pending
- id: install
  content: Copy .github/ci-workflows/*.yml into .github/workflows/ byte for byte
  status: pending
- id: changelog
  content: Add a changelog entry in repos/aura-harness/changelog.d/
  status: pending
- id: ship
  content: git_ship and note whether GitHub accepts the workflow-file push
  status: pending
- id: verify
  content: Confirm the PR's CI run gets past the missing Cargo.toml, or report the owner action with evidence
  status: pending
---

# Install the monorepo CI workflows

GitHub CI fails because the live workflows in .github/workflows/ still run cargo from the repo top, which has no Cargo.toml since the repos/ move; install the already-fixed templates from .github/ci-workflows/, or, if the agents' GitHub App can't push workflow files, hand the user the one command that does.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Copy .github/ci-workflows/*.yml into .github/workflows/ byte for byte
- [ ] Add a changelog entry in repos/aura-harness/changelog.d/
- [ ] git_ship and note whether GitHub accepts the workflow-file push
- [ ] Confirm the PR's CI run gets past the missing Cargo.toml, or report the owner action with evidence

<!-- end of generated header: edit below -->

## What the run logs show

Billing and runners are fine: jobs get a runner, install the toolchain and run for minutes (the PR #603 CI run took 3m29s). Every cargo step then dies at once, for example in job 145507122799 (cargo test) and 145507122754 (cargo fmt):

```
error: could not find `Cargo.toml` in `/home/runner/work/aura-harness/aura-harness` or any parent directory
```

The live `.github/workflows/ci.yml` (and `security.yml`, `publish-ghcr.yml`, `eval-live.yml`, `invariants.yml`) still assume the harness sits at the repo top. Since the `repos/` move it lives in `repos/aura-harness`, and the top has no workspace. Local `cargo fmt` passes because agents run it from `repos/aura-harness`.

## Why it was never fixed

The fixed workflows already exist in `.github/ci-workflows/` (with `defaults.run.working-directory: repos/aura-harness`, `rust-cache` `workspaces`, `paths` filters, plus new `gateway.yml` and `aura-db.yml`). `docs/monorepo.md` section 10.10 records that the agents' GitHub App has no workflows permission, so a person was meant to run `bash scripts/install-ci-workflows.sh`. That never happened: there is no `install-ci-workflows` branch or PR on origin. The merge queue gates on `.aura/queue-check.sh`, not on GitHub checks, which is why work kept landing while CI stayed red.

## The fix

- Start a fresh branch with `git_start_task` and copy each `.github/ci-workflows/*.yml` byte for byte into `.github/workflows/`, exactly what the install script does, so its later runs report nothing to do.
- Add a changelog entry in `repos/aura-harness/changelog.d/` named after the branch.
- Ship with `git_ship`. If the push goes through, watch the PR's CI run with `gh run list` / `gh run view` and confirm the cargo steps run real checks (no more missing `Cargo.toml`); any genuine fmt/clippy/test failures that show up are reported, not fixed here.

## If GitHub refuses the push

GitHub rejects workflow-file pushes from an App without the Workflows permission ("refusing to allow a GitHub App to create or update workflow ... without `workflows` permission"). In that case nothing in the repo can fix it, and the report to COO2 (plus one `needs_user` channel post) names the two ways the owner can unblock it:

- Run `bash scripts/install-ci-workflows.sh` from an up-to-date checkout (over HTTPS first `gh auth refresh -s workflow`), then merge the `install-ci-workflows` PR it opens.
- Or grant the agents' GitHub App "Workflows: Read and write" in the cypher-asi org's installed GitHub Apps settings, after which an agent can ship this branch again.

The local branch is then dropped, since it cannot be pushed.
