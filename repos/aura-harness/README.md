# AURA

AURA is a runtime for AI agents. You give an agent a task; it thinks with a language model, acts through tools (reading and writing files, running commands, calling services), and writes every step it takes to its own permanent log. Afterwards you can read that log to see exactly what the agent saw, decided and did. Many agents can run at the same time without getting in each other's way.

The native desktop app, iPhone app, account service, terminal UI and agent runtime live in this repository. Native clients share one ZOS-authenticated account across devices. External clients can also drive the harness over HTTP and WebSocket.

The harness is one of the projects of this repo, in `repos/aura-harness`, beside [aura-gateway](../aura-gateway/README.md) and [aura-db](../aura-db/README.md); [docs/monorepo.md](../../docs/monorepo.md) maps them. Run every command below from this folder.

## Principles

1. **Every agent keeps its own audit log.** Each agent has one append-only log. Nothing is edited or deleted, so any agent's history can be read back from its log alone.
2. **Every action goes through the agent's kernel.** Model calls, tool calls and spawning helper agents all pass through one checkpoint that decides whether they're allowed and records them.
3. **One writer per agent; separate agents run in parallel.** Only one task advances a given agent at a time, so its log stays in order, while unrelated agents run concurrently.
4. **The wire API is the contract.** Outside apps talk to AURA over HTTP and WebSocket. The Rust crates are internal packaging, not a public library.

Each session also runs in a mode (`agent`, `plan`, `ask` or `debug`) that limits what its tools may do; for example, `plan` can write Markdown plans but not code.

## How to run

You need Rust and LLVM/Clang (Linux also needs `libdbus-1-dev` and `pkg-config`; see [running](docs/running.md)).

```sh
cargo run                   # shared account app, sign in with ZOS
cargo run -- desktop --mobile-preview   # compact view of the same account
cargo run -- desktop --mobile-preview --demo   # interactive preview without an account
cargo run -- desktop --standalone   # original workstation interface
cargo run -- --terminal     # terminal interface
cargo run -- login          # optional: unlock cloud models (or /login in the UI)
cargo run -- run --ui none  # headless server on 127.0.0.1:8080
```

In the terminal UI, `/model` switches between local and cloud models, and `/login claude`, `/login chatgpt` or `/login openrouter` adds models billed to your own plan or OpenRouter credits; see [running](docs/running.md#local-model-by-default-login-optional). The badge next to the model is the approval level: `yolo` (the default) asks nothing while confining commands to writing inside the current folder, `ask` asks before edits and commands outside the allow list, and `strict` asks for everything but reads. Change it with `/approval` or Shift+Tab; see [the CLI docs](docs/cli.md#long-tasks-in-the-terminal).

Or with Docker:

```sh
docker build -t aura . && docker run -p 8080:8080 aura
```

## Resources

| Page | What's in it |
|------|--------------|
| [Native desktop and iOS app](docs/native-app.md) | Account setup, shared state, phone preview and iOS builds. |
| [Running and deployment](docs/running.md) | Prerequisites, build commands, Docker, hosted (Render) setup. |
| [API](docs/api.md) | Every HTTP and WebSocket endpoint, starting with `POST /v1/run`. |
| [CLI](docs/cli.md) | The `aura` and `aura-node` binaries, commands and flags. |
| [Configuration](docs/configuration.md) | Environment variables and authentication. |
| [Built-in agents](docs/agents.md) | The permanent agents AURA ships, the 3D specialists and their built-in skills, and what is tested. |
| [Integrations](docs/integrations.md) | The standard way to plug in an external service (GitHub, boxd, RunPod, ...): manifest, credentials, health checks, agent tools. |
| [Run traces](docs/run-traces.md) | Recorded runs, rewards, the graph view, evals, branching and training-data export. |
| [Boot logs](docs/boot-logs.md) | What each cloud machine boot recorded (the boot journal and the app's log) and how to find slow or failing boots across days, builds and channels. |
| [Architecture](docs/architecture.md) | The ten-layer crate map, request flow, mode resolution, tool authorization, per-crate reference. |
| [Invariants](docs/invariants.md) | The 15 guarantees behind the principles and the CI checks that enforce them. |
| [Development](docs/development.md) | Format, lint and test commands, CI gates, how to add crates and tools. |
| [Changelog](CHANGELOG.md) | What changed, phase by phase. |

## Directory structure

```text
aura-harness/
  src/             aura binary entry point
  crates/          50 library crates in 13 layers (see docs/architecture.md)
  tests/           workspace-level integration and boundary tests
  evals/           agent evaluation scenarios
  docs/            the pages listed under Resources
  scripts/         check_invariants.sh and check_file_size.sh (CI gates)
  .github/         CI workflows
  Cargo.toml       workspace root
  Dockerfile       container image (headless, port 8080)
  .env.example     environment variable template
```

## License

MIT (declared in [`Cargo.toml`](Cargo.toml)).
