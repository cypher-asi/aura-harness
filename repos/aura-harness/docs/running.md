# Running Aura

## Prerequisites

- A Rust toolchain (pinned by [`rust-toolchain.toml`](../rust-toolchain.toml)).
- LLVM / Clang, for the RocksDB build.
- On Linux, `libdbus-1-dev` and `pkg-config` for the keyring's Secret Service backend:
  - Debian / Ubuntu: `sudo apt install libdbus-1-dev pkg-config`
  - Fedora: `sudo dnf install dbus-devel pkgconf-pkg-config`

macOS and Windows need no extra system packages. Everything else, including the wire-protocol types, lives in this workspace; there is no sibling-repo checkout.

## Build and run

```sh
cargo build --release

# Desktop window — defaults to a small local model, no account needed
ollama pull qwen3:4b                      # one-time, ~2.5 GB
OLLAMA_CONTEXT_LENGTH=32768 ollama serve  # in another terminal
cargo run

# The same UI in this terminal
cargo run -- --terminal

# Plan mode (desktop or terminal)
cargo run -- --mode plan

# Headless node, same binary
cargo run -- run --ui none

# The hub with no UI, as a service (docs/aura-in-the-cloud.md P4)
cargo run -- hub serve --dir ./aura_data

# Standalone server binary
cargo run -p aura-node --bin aura-node
```

## Desktop app

`aura` with no subcommand opens the desktop window, `aura-desktop`: the terminal UI in a native window: the same agent session, the same screen and the same keys, drawn on the GPU ([wgpu](https://wgpu.rs)) on a cell grid instead of through a terminal emulator, and on the CPU when no GPU is available. Box-drawing lines, block characters, braille spinners and status symbols are drawn as shapes, so borders join without gaps and symbols missing from the font still render. `aura --terminal` (or `aura run`) runs in the terminal instead, and so does `aura` when there's no display to open a window on, such as over SSH. Builds with `--no-default-features` leave the desktop app out; the Docker images do.

```sh
cargo run --release                                          # agent in the current directory
cargo run --release -- desktop --workspace ~/proj            # agent in another folder
cargo run --release -- --mode plan
cargo run --release -- desktop --demo                        # scripted session, no model needed
cargo run --release -p aura-desktop                          # the window on its own binary
```

`aura desktop` takes the terminal's `--dir`, `--provider`, `--mode`, `--approval`, `--theme`, `--verbose` and `--allow-unrestricted-full-access`. Every terminal key works the same way, including Ctrl+C (copy a selection, interrupt the agent, or quit when idle) and Ctrl+D. Drag to select text in a panel, the to-do list, a queued message or the status line under the input; it's copied when you let go, and a drag never clicks the item it starts on. On top of that, the window handles what a terminal emulator would:

| Keys (Cmd on macOS) | Action |
|---|---|
| Ctrl+Shift+C | Copy the selection |
| Ctrl+V, Ctrl+Shift+V, Shift+Insert | Paste into the input, as in the terminal: an image, or a path to one, is attached |
| Ctrl+= / Ctrl+- / Ctrl+0 | Larger / smaller / default text |
| Ctrl+Shift+T (Cmd+T) | New tab |
| Ctrl+Shift+W (Cmd+W) | Close the tab; its projects move to the tab before it |
| Ctrl+1 … Ctrl+9, Alt+1 … Alt+9 (Cmd+1 … Cmd+9) | Go to the tab with that number |
| Ctrl+Tab / Ctrl+Shift+Tab | Next / previous tab (Ctrl on macOS too) |

The strip along the top holds the tabs, numbered from 1, a `+` box, and a wide box naming the project and agent the tab in front shows. A tab is a workspace: it holds some of the projects and shows only those, in its own copy of the UI with its own draft, panels, overlays, scroll position and selection. The window starts with every project in one tab. `+` starts a new agent in a tab of its own, and a project created in a tab (`+ New project`, Ctrl+N) stays in that tab. All tabs share the one session, so agents keep working in tabs that aren't in front; a bar under a tab's number marks one with an agent at work. Closing a tab (middle click, or Ctrl+Shift+W) moves its projects to the tab before it and stops nothing. Which projects are in which tab is kept in `desktop_tabs` in the data directory and comes back on the next start.

Turn alerts follow the terminal's settings; where the terminal rings the bell, the window asks for attention instead.

Text is set in Geist Mono, bundled (SIL Open Font License, [`assets/fonts/OFL.txt`](../crates/surface/aura-desktop/assets/fonts/OFL.txt)).

| Variable | Effect |
|---|---|
| `AURA_DESKTOP_MONO_FONT` | Another installed monospace family, e.g. `JetBrains Mono` |
| `AURA_DESKTOP_FONT_FILES` | Extra font files to load, separated like `PATH` |
| `AURA_DESKTOP_FONT_SIZE` | Starting text size in pixels (default 14) |
| `AURA_DESKTOP_SCROLL_SPEED` | How far the wheel and touchpad scroll, times the default (default 1, e.g. `1.5`) |
| `AURA_DESKTOP_PERF` | Log startup time and, every five seconds, update / render / paint / show timings, frames shown and skipped, and rows painted to stderr |
| `AURA_DESKTOP_RENDERER` | `cpu` draws on the CPU whatever the machine has; `gpu` draws on whatever graphics adapter there is, a software one included. Unset, the GPU is used unless the only adapter is a software one |
| `AURA_SUPERVISE` | `0` runs the desktop app without its supervisor, the small process that starts it again after a crash or a freeze of 5 minutes and ends a quit that hangs (a programmed agent, `docs/programmed-agents.md`: AGENTS and each channel's MEMBERS list its instance `SUP1`, none then; `docs/app-supervisor.md`). Closing the terminal it was started from ends neither it nor the app; Ctrl+C there still quits both |
| `AURA_DESKTOP_NATIVE_PANELS` | `0` paints the side panels' lists and documents from the terminal UI's cells, as before the window drew them from what they show (the lists CHANNELS, PROJECTS, AGENTS, ARCHIVE, INTEGRATIONS, WORKFLOWS, BENCH, KERNEL, MEMBERS, INBOX, a channel's MEMBERS and HISTORY, MEMORY, QUEUE, FILES, REPO, PROCESSES, TASKS and TRACE, and the documents POLICIES, HOST, a channel's INFO and QUEUE). They look the same either way |

On Linux the window opens on Wayland, or on X11 when `WAYLAND_DISPLAY` is unset; nothing beyond the packages above is needed to build it. `WGPU_BACKEND=gl` forces OpenGL when Vulkan drivers misbehave, and `AURA_DESKTOP_RENDERER=cpu` forces the CPU renderer. Editing a permanent agent opens `$VISUAL` / `$EDITOR`; editors that need a terminal (vim, nano, helix…) can't run in a window, so the file opens in the system's default app instead and is reloaded the first time you save it.

The node listens on `127.0.0.1:8080` by default. Start work with `POST /v1/run` and follow it on `WS /stream/:run_id`; see [api.md](api.md). Environment variables are listed in [configuration.md](configuration.md); copy [`.env.example`](../.env.example) as a starting point.

## Local model by default, login optional

The terminal UI starts on `gate`, which with nothing signed in sends every turn to `local/qwen3:4b`, served by [Ollama](https://ollama.com) (0.14+, which exposes the Anthropic-compatible `/v1/messages`). It runs on CPU and supports tool calling. Nothing is sent to aura-router and no login is needed. If Ollama isn't running or the model isn't pulled, the chat shows setup instructions.

- `/model` opens the model selector. It has two tabs: "Ready" (Gate and every model you can run now) and "Sign in" (models that need a sign-in first). Tab or ←/→ switches tabs, ↑/↓ and Enter pick, typing filters by id or label, Backspace edits the filter, and Esc clears the filter, then closes. `/model <id>` switches directly, for example `/model local/qwen3:8b`. A short name picks the best match you can run: `/model opus` the newest Opus, `/model deepseek` the best DeepSeek, `/model sonnet 4.5` that version, `/model openrouter opus` that route. Exact ids (`claude/claude-opus-4-7`) and full model names (`claude-opus-4-6`) are used as given. The header shows the active model, backend, and user, such as `qwen3:4b · local · guest`.
- `/login` inside the chat signs in with zID (email and password through zauth), which unlocks the aura-router cloud models once aura-router accepts zauth tokens ([Signing in](../README.md#signing-in)). Picking a model on the "Sign in" tab starts its sign-in and switches to that model once it succeeds. `/logout` switches a cloud model back to `gate`.
- `/login openrouter` links your OpenRouter account through the browser (`/login openrouter paste` on a headless machine, which also accepts an existing `sk-or-…` key). Its `openrouter/<vendor>/<model>` models are billed to your OpenRouter credits. `/logout openrouter` unlinks it.
- `/unlock-keyring` (or Unlock keyring in the `/` menu) shows the OS keyring's unlock prompt. Only this command shows it: aura's own keyring reads never do. Use it when the app says the keyring is locked, for example after an auto-login desktop started gnome-keyring locked. The encrypted database and your agents open once it is unlocked, and saved sign-ins are read again, with no restart.
- The last choice is saved to `AURA_HOME/tui.json`. `AURA_DEFAULT_MODEL` overrides it.
- Other local options: `qwen3:1.7b` for very small machines, or `qwen3:8b` / `qwen2.5-coder:7b` for better quality. Set `AURA_LOCAL_MODEL` to change the default.

The headless node and `aura-node` are router-only.

## Docker

The [`Dockerfile`](../Dockerfile) builds the harness. Its build context is the repo's top, not this folder, since it needs `rust-toolchain.toml` and `repos/aura-db`; run it from the top:

```sh
docker build -f repos/aura-harness/Dockerfile -t aura .
docker run -p 8080:8080 aura
```

The image runs `aura run --ui none` as a non-root user, listens on `:8080`, and sets `AURA_DATA_DIR=/data`.

## Hosted deployment (Render)

Use [`Dockerfile.render`](../Dockerfile.render), built from the repo's top as well (`docker build -f repos/aura-harness/Dockerfile.render .`). It binds to `0.0.0.0:10000`, exposes `/health`, and is published by the `Publish GHCR image` workflow as `ghcr.io/cypher-asi/aura-harness:<tag>`. Non-loopback services should require bearer auth:

```sh
AURA_LISTEN_ADDR=0.0.0.0:10000
AURA_NODE_REQUIRE_AUTH=1
AURA_NODE_AUTH_TOKEN=<shared-secret>
AURA_OS_SERVER_URL=https://YOUR-AURA-OS-SERVICE.onrender.com
```

Pair that with `LOCAL_HARNESS_URL=https://YOUR-HARNESS-SERVICE.onrender.com` and `LOCAL_HARNESS_AUTH_TOKEN=<shared-secret>` on `aura-os`. The shared secret authenticates only the transport hop; user and model auth still travel inside `RuntimeRequest.auth_jwt`.
