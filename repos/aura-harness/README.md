# AURA

AURA is a runtime for AI agents. You give an agent a task; it thinks with a language model, acts through tools (reading and writing files, running commands, calling services), and writes every step it takes to its own permanent log. Afterwards you can read that log to see exactly what the agent saw, decided and did. Many agents can run at the same time without getting in each other's way.

You can use AURA from a terminal UI on your machine, or run it as a server that other apps (such as `aura-os`) drive over HTTP and WebSocket.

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
ollama pull qwen3:4b        # one-time; the UI defaults to this local model
cargo run                   # desktop window (no account needed)
cargo run -- --terminal     # the same UI in this terminal
cargo run -- --mode plan    # desktop window in plan mode
cargo run -- login          # optional: sign in with zID (or /login in the UI); see Signing in
cargo run -- run --ui none  # headless server on 127.0.0.1:8080
```

In the terminal UI, `/model` switches between local and cloud models, and `/login claude`, `/login chatgpt` or `/login openrouter` adds models billed to your own plan or OpenRouter credits; see [running](docs/running.md#local-model-by-default-login-optional). The badge next to the model is the approval level: `yolo` (the default) asks nothing while confining commands to writing inside the current folder, `ask` asks before edits and commands outside the allow list, and `strict` asks for everything but reads. Change it with `/approval` or Shift+Tab; see [the CLI docs](docs/cli.md#long-tasks-in-the-terminal).

Or with Docker:

```sh
docker build -t aura . && docker run -p 8080:8080 aura
```

## Signing in

The app's only sign-in is **zID**, through zauth (`https://zauth.zero.tech`): `aura login` or `/login` asks for an email and password and signs in with OPAQUE, so the password never leaves this machine. zauth answers with a 15-minute access token and a 30-day refresh token. The app keeps both in the OS keyring (or `~/.aura/zid.json`, sealed), renews the access token before it expires (refresh tokens rotate, and only one aura process renews at a time), and revokes the session at zauth on `aura logout`.

**Why zID, and only zID.** aura-api, the backend Aura API, accepts only zauth's tokens, so attachment uploads and the phone link need a zID sign-in. Keeping a zOS sign-in beside it would have meant two accounts per user and two owners for every plan link and cloud machine. So the zOS sign-in (`zosapi.zero.tech`) is gone, with its stored token and `aura login zos`, and the zID access token is the one bearer the app sends everywhere. Linked plans and cloud machines are owned by the zID identity (`zid:<identity id>`), and aura-db personal organizations are keyed by it.

**Nothing made under zOS ids is migrated.** Plan links owned by a zOS user are dropped (sign in with zID and link the plans again; links made while signed out stay and move with `aura auth move --to-zid`). Cloud machines and names placed under a zOS user no longer belong to anyone signed in, and organizations made in aura-db under zOS ids aren't moved over. The old zOS session is deleted at the first zID sign-in or sign-out.

**What still refuses the zID token: zpay, until it accepts zauth tokens.** aura-gateway takes the zID token and sends that same token to zpay at `https://zpay.zero.tech` to check and debit credits (it holds no zpay key), but zpay's routes don't take a user's zauth token yet. Until they do:

- aura-gateway's billed calls are refused (`403`): the `aura-*` cloud models, Aura credits, the plan-limit fallback to aura-gateway (`AURA_PLAN_LIMIT_FALLBACK=zos`), and cloud machines' calls to aura-gateway models. Models on a linked Claude, ChatGPT or OpenRouter plan and local models keep working.
- Billing (Profile › Billing), which goes through aura-gateway to zpay's user routes, which still check RS256 or zOS tokens, not zauth's EdDSA ones.

What works with zID now: attachment uploads to aura-api, Notes sync and the phone link, both sides: the phone app signs in with the same zID account through zauth (`docs/native-app.md`). All three reach aura-api at `https://api.aura.ai` unless `AURA_API_URL` names another deployment, so a zID sign-in is all they need.

## Resources

| Page | What's in it |
|------|--------------|
| [Running and deployment](docs/running.md) | Prerequisites, build commands, Docker. |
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
