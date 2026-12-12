# Aura

This repo holds the Aura projects side by side under `repos/`, each a
Cargo workspace of its own but the website, an npm project:

| Project | What it is |
|---|---|
| [`repos/aura-harness`](repos/aura-harness/README.md) | The agent harness: the `aura` CLI, the desktop and terminal UI, the node, the swarm and its tools |
| [`repos/aura-gateway`](repos/aura-gateway/README.md) | The model proxy and billing service the Aura network calls, served at https://gateway.aura.ai |
| [`repos/aura-db`](repos/aura-db/README.md) | The Postgres data layer: its crates, schema, migrations and local dev setup |
| [`repos/z-billing`](repos/z-billing/README.md) | The billing service: credit accounts, plans and subscriptions through Stripe, usage pricing |
| [`repos/aura-api`](repos/aura-api/README.md) | The backend Aura API: a hosted service that checks zOS sign-ins through the gateway, serves database requests through aura-db, and keeps chat uploads in the private Blob store (the app holds no Blob token) |
| [`repos/aura-website`](repos/aura-website/README.md) | The aura.ai website: React, TypeScript and Vite, checked with npm, not cargo |

[`docs/`](docs/README.md) has what is about all of them: how the repo is
laid out and why ([monorepo.md](docs/monorepo.md)), and how agents plan,
build and ship in it ([software-factory.md](docs/software-factory.md)).

## Building

There is no workspace at the top: run `cargo` in a project's folder.

```sh
cd repos/aura-harness && cargo run        # the harness's desktop window
cd repos/aura-gateway && cargo run         # the gateway, on :3000
cd repos/z-billing && cargo test          # the billing service's tests
cd repos/aura-api && cargo run   # the backend API, on :8080
cd repos/aura-website && npm ci && npm run dev   # the website, on :5173
```

One `rust-toolchain.toml` at the top pins the toolchain for every project
to a Rust version (1.100.1), bumped only on purpose.
The merge queue checks each change with `.aura/queue-check.sh`, which runs
the checks of the projects it touches, the harness's `cargo fmt --check`
and the 500-line Rust file limit
(`repos/aura-harness/scripts/check_file_size.sh`) first, then
`cargo clippy -- -D warnings`, then the build and tests.

The CI workflows are kept in `.github/ci-workflows/`. Agents edit them
there but can't install them: their GitHub App tokens have no `workflows`
permission (repos/aura-harness/docs/cloud-isolation.md, step I8). A
person installs them with `bash scripts/install-ci-workflows.sh`, which
opens a PR ([monorepo.md, 10.10](docs/monorepo.md)), and the merge
queue, whose own token keeps `workflows`, lands it.
