### One command installs the CI workflows

##### Added

- `bash scripts/install-ci-workflows.sh` installs the CI workflows kept in
  `.github/ci-workflows/` (the harness's, the new `gateway.yml` and
  `aura-db.yml`, each run from its project's folder under `repos/` and only
  when that project changes). It shows the diff, asks, commits on the
  branch `install-ci-workflows` as you, pushes it with your git and opens
  the PR with `gh` (or prints the command). It never pushes `main`, and a
  second run changes nothing. Before, the workflow text in
  `docs/monorepo.md` 10.10 had to be pasted by hand.

##### Changed

- `Dockerfile` and `Dockerfile.render` build from the repo's top
  (`docker build -f repos/aura-harness/Dockerfile.render .`): they need the
  top's `rust-toolchain.toml` and `repos/aura-db`, which the harness uses
  by path. Each has its own `<Dockerfile>.dockerignore` in place of the old
  `.dockerignore`.
