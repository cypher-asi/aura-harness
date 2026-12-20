# Configuration

The node reads configuration from environment variables via `NodeConfig::from_env()` in [`crates/surface/aura-node/src/config/mod.rs`](../crates/surface/aura-node/src/config/mod.rs); agent and subagent settings come from [`aura-config`](../crates/config/aura-config). Copy [`.env.example`](../.env.example) as a starting point.

## LLM routing

Cloud LLM traffic billed to the zOS account goes through the AURA router (proxy) with a per-request JWT. The terminal UI also calls providers directly for models you link yourself: `claude/*` and `chatgpt/*` with a linked plan, and `openrouter/*` with a linked OpenRouter account, each with your own credentials. The JWT is never sent to them. `local/*` models go to a local Anthropic-compatible server (Ollama); those requests never carry the JWT either. Headless `aura-node` is router-only.

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_LOCAL_MODEL` | `qwen3:4b` | Default local model for the terminal UI (sent to Ollama as-is; selected as `local/<name>`). |
| `AURA_LOCAL_MODEL_URL` | `http://127.0.0.1:11434` | Local Anthropic-compatible server (Ollama 0.14+). |
| `AURA_LOCAL_CONTEXT_TOKENS` | `32768` | Context window assumed for local models. Start Ollama with a matching `OLLAMA_CONTEXT_LENGTH`. |
| `AURA_GATEWAY_URL` | `https://gateway.aura.ai` | The Aura gateway (aura-gateway). |
| `AURA_OPENROUTER_URL` | `https://openrouter.ai/api` | OpenRouter API base for `openrouter/*` models (`/v1/messages`, `/v1/models`); the sign-in page is derived from it. A value that is not HTTPS and not loopback is ignored. |
| `AURA_GATEWAY_JWT` | — | JWT for terminal/CLI sessions (or run `aura login`). WebSocket clients supply their own. |
| `AURA_DEFAULT_MODEL` | `claude-opus-4-6` | Model sent to the router only when the request did not pin one. In the terminal UI, setting it overrides `gate` and the saved `/model` choice. Legacy `AURA_ANTHROPIC_MODEL` is still read as a fallback. |
| `AURA_MEMORY_MODEL` | `aura-claude-haiku-4-5` | Low-cost model for background memory extraction and consolidation, independent of the chat model. |
| `AURA_TITLE_MODEL` | Gate's classifier | Model that titles an agent's chat after its first turn, shown in the agents list instead of a placeholder name like `Agent 2`. Defaults to the model Gate classifies prompts with: the cheapest fast model you can run (Haiku on a linked Claude plan or aura-gateway), else the local default. |
| `AURA_DEFAULT_FALLBACK_MODEL` | — | Optional secondary model used on 429/529 retries. |
| `AURA_MODEL_TIMEOUT_MS` | `300000` | LLM request timeout. |
| `AURA_GENERATION_STREAM_IDLE_TIMEOUT_SECS` | `300` | Maximum quiet window while proxying generation SSE from the router before emitting `STREAM_IDLE_TIMEOUT`. |
| `AURA_LLM_MAX_RETRIES` | `8` | Per-model retry budget before falling back. |
| `AURA_LLM_MAX_RETRY_WAIT_SECS` | `300` | Longest wait a rate-limited (429) model call retries through. A provider asking to wait longer, like a Claude or ChatGPT plan's 5-hour or weekly limit, ends the turn at once with the limit and when it resets. |
| `AURA_PLAN_LIMIT_FALLBACK` | `off` | `zos` continues a `claude/*` model whose Claude plan hit its limit on the same model through aura-gateway (`claude/X` → `aura-X`), billed to your zOS account, until the plan resets. Needs a zOS sign-in. See [Plan-limit fallback](#plan-limit-fallback). |
| `AURA_DISABLE_PROMPT_CACHING` | — | `1` / `true` / `yes` disables prompt-caching directives. |
| `AURA_PROMPT_CACHE_TTL` | `5m` | `1h` keeps Anthropic prompt-cache entries for an hour instead of five minutes, so a session that pauses between turns still gets cache hits. Writes cost more than with the 5-minute cache. Read once at startup. |

Further optional tuning (read by `AnthropicConfig::from_env`): `AURA_LLM_BACKOFF_INITIAL_MS` (`250`), `AURA_LLM_BACKOFF_CAP_MS` (`30000`), `AURA_LLM_MIN_REQUEST_INTERVAL_MS` (`0` = disabled), `AURA_LLM_EMERGENCY_BODY_CAP_BYTES` (`524288`; `0` disables), `AURA_LLM_CLOUDFLARE_MAX_RETRIES` (`3`).

### Plan-limit fallback

By default a `claude/*` turn that hits the Claude plan's 5-hour or weekly limit ends with the limit and when it resets. With `AURA_PLAN_LIMIT_FALLBACK=zos`, or `/model fallback zos` for the agent on screen (`/model fallback off` turns it off again, `/model fallback default` has the agent follow the variable again, `/model fallback` says what it is and whether that is the agent's own choice or the default), the refused call is retried once on the model's aura-gateway twin with the same conversation, billed to the zOS account. The chat says "Claude plan limit reached; continuing on zOS credits" once, and the agent's row says so until the plan's reset time. Until then its calls go straight to the twin; the first call after it goes back to the plan, and the chat says so. With several Claude accounts linked ([Several accounts of a plan](cli.md#several-accounts-of-a-plan)), a call that reaches one account's limit moves to another account first; the fallback starts only once every account has reached its limit, and the plan's reset time is then the soonest of theirs.

The twin's calls are recorded under the twin (`aura-X`) and priced at the model's list price, like any aura-gateway call. A reply's footer and `/cost` count them under aura-gateway, the zOS account, not under the Claude plan; the cost of the turn, the session and the agent's work includes them.

There is no fallback, and the turn fails exactly as before, when it is off, when zOS isn't signed in (`/login`), or for any model outside `claude/*`. If the twin fails too, the turn fails with the twin's error. A `/model fallback` choice is kept with the agent (on its row in the agent registry, in the agent-state database under the data directory), so it is still there after the app restarts. It wins over `AURA_PLAN_LIMIT_FALLBACK` either way: an agent that chose `off` stays off with the variable at `zos`, and one that chose `zos` keeps it with the variable unset. The variable is the default for agents that never chose, or that dropped their choice with `/model fallback default`, which removes it from the registry too, so the agent keeps following the variable after a restart.

Cloud agents behave the same: the hub sends each agent's choice with its turn (`ModelSelection.plan_limit_fallback`), together with the zOS token it already sends for `aura-*` models, so the machine needs no secret of its own. Without a zOS sign-in on the hub there is no token, and no fallback.

## Chat attachments (aura-api)

Uploaded images and files are kept in the data dir, with a durable copy at aura-api, the backend Aura API (`repos/aura-api`), sent with the signed-in user's ZID token. aura-api holds the Vercel Blob token; the app holds none. Without a ZID sign-in, uploads stay on this computer. See [attachments.md](attachments.md#durable-copies-aura-api).

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_API_URL` | `https://api.aura.ai` | aura-api's origin, where chat attachment uploads, the phone link's device relay and Notes sync go: `https://host[:port]`, or `http` for `localhost`, `127.0.0.1` or `[::1]`, to use another deployment. Unset or blank is the hosted aura-api at `https://api.aura.ai`, so attachments and the phone link need only a ZID sign-in. A value that isn't an origin is logged and uploads stay on this computer. |
| `AURA_PHONE_LINK` | unset | Overrides the app's phone link setting (Settings › Account › Share with my phone, off until the user turns it on) for how each start begins, for dev and CI: `1`, `true`, `on` or `yes` starts it on, any other word off; unset or blank uses the saved setting. The phone link shares this app's channels with the phone app through aura-api's device relay (`AURA_API_URL`, else `https://api.aura.ai`), and lets the phone send messages and answer approvals here (`docs/native-app.md`). Needs a ZID sign-in. |

The app no longer reads `BLOB_READ_WRITE_TOKEN`: set it on aura-api instead. One left in a `.env` is never exported to agent shells, and one in the environment the app starts with is taken out of it.

## Agent mode

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_DEFAULT_MODE` | `agent` | Session mode when the request (or `--mode`) does not set one: `agent`, `plan`, `ask` or `debug`. A non-`agent` default makes dev-loop and task-run requests fail with `400` unless they pass `mode: "agent"`. The older name `AURA_FLEET_DEFAULT_MODE` is still read when the new one is unset. |
| `AURA_TRACE` | `decisions` in the terminal UI; unset elsewhere | Run-trace capture level: `off`, `decisions` or `full`. The terminal UI records every conversation unless set to `off`; the gateway and automaton tasks record only when it is set. See [run-traces.md](run-traces.md). |
| `AURA_SUBAGENT_MAX_RUNNING` | `32` | Most spawned agents (from `task` or `spawn_agent`) that may run at once across the node. A spawn beyond the limit fails with an error the parent agent sees. |
| `AURA_LOCAL_GIT` | on | Set to `off`, `0`, `false` or `no` to stop the local git agent, which keeps your own checkout's main in step with what lands for channels whose coordinator runs on this computer. See [local-git.md](local-git.md). |
| `AURA_LOCAL_GIT_RECOVER` | on | Set to `off`, `0`, `false` or `no` to keep the local git agent from recovering a diverged main: by default, when your main has commits origin lacks and origin moved on, it keeps those commits on an `aura/recovered-<target>-<sha8>` branch and moves main to origin's. See [local-git.md](local-git.md). |
| `AURA_COORDINATOR_ALWAYS_ON` | on | Set to `off`, `0`, `false` or `no` to make the user's Stop on a channel's coordinator last until the user writes to it, as it does for members: mail for it is dropped meanwhile. On, a Stop ends only the coordinator's current work and it keeps taking its members' reports. Read when the app starts. See [agents.md](agents.md#coordinators-stay-on). |

## Terminal long runs

A terminal turn has no iteration cap and no time limit: it runs until the agent is done, you cancel it, or one of these limits stops it.

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_TUI_TURN_TIMEOUT` | — (no limit) | Stop a turn that runs longer than this: `90s`, `45m`, `2h`, or a bare number of minutes. |
| `AURA_TUI_MAX_TURN_COST_USD` | — (no limit) | Stop a turn once its model calls cost more than this many US dollars at API list prices. |
| `AURA_COMPACTION_TRIGGER` | `0.70` | Context use (0.0–1.0) at which the terminal starts compacting history. Below it the transcript is left untouched so its prompt-cache prefix keeps matching. Other agent loops (the node's chat sessions, automatons, spawned agents) use the same `0.70` default (`aura_config::COMPACTION_TRIGGER_DEFAULT`). |
| `AURA_TUI_MODE` | `AURA_DEFAULT_MODE` | Work mode the terminal starts in when `--mode` is not given: `agent`, `plan`, `read-only` or `debug`. The removed names `default`, `accept-edits` and `unrestricted` are ignored with a warning; use `AURA_TUI_APPROVAL` for how much asks. `aura -p` does not read it. |
| `AURA_TUI_APPROVAL` | `yolo` | Approval level the terminal and desktop start at when `--approval` is not given: `yolo` (nothing asks; commands write only inside the folder), `ask` or `strict`. `aura -p` does not read it. |
| `AURA_YOLO_WRITABLE_PATHS` | — | Extra folders, separated like `PATH`, that `yolo` commands may write to besides the working folder, temp folders and package caches. |
| `AURA_TUI_APPROVAL_TIMEOUT_SECS` | `600` | Seconds an approval prompt waits for an answer. When it runs out, the tool call is denied and the turn goes on. |
| `AURA_TUI_NOTIFY_AFTER_SECS` | `10` | A finished turn that took at least this many seconds rings the bell (and sends a desktop notification if those are on). `0` alerts after every turn. |
| `AURA_TUI_BELL` | `1` | Set to `0` to stop the terminal bell for finished turns and approval prompts. |
| `AURA_TUI_DESKTOP_NOTIFY` | `0` | Set to `1` to also send desktop notifications, through `notify-send` on Linux or `osascript` on macOS. A notifier that hangs is killed after 5 seconds. |
| `AURA_CHECK_COMMAND` | — (from `AGENTS.md`) | Command run after each step in which the agent edited files; a failure is given to the agent. Overrides any `check:` line or `check` block in the project's `AGENTS.md`. `off` disables the check entirely. |
| `AURA_CHECK_TIMEOUT` | `120` | Time limit for one check run: seconds, or `90s` / `5m`. At most 30 minutes. |
| `AURA_WEB_FETCH_ALLOW_PRIVATE` | `false` | Let `web_fetch` read `localhost` and private-network addresses (e.g. a local dev server). Redirects are checked the same way. |
| `AURA_WEB_SEARCH_PROVIDER` | first configured | `brave`, `tavily`, `searxng` or `off`. Without it, `web_search` uses the first provider whose variable below is set. |
| `BRAVE_API_KEY` (alias `BRAVE_SEARCH_API_KEY`) | — | Brave Search API key for `web_search`. |
| `TAVILY_API_KEY` | — | Tavily API key for `web_search`. |
| `AURA_SEARXNG_URL` | — | Root URL of a SearXNG instance for `web_search`, e.g. `http://localhost:8888`. Its `settings.yml` must list `json` under `search.formats`. |

Web requests time out after 20 seconds (10 seconds to connect). Without a search provider, `web_search` is still offered and answers with what to set.

## Project instructions

Terminal agents load `AGENTS.md`, `CLAUDE.md` and Cursor rules from their working folder and the folders above it, plus `AGENTS.md` in `AURA_HOME` (default `~/.aura/AGENTS.md`) for instructions that apply to every project. See [Project instructions](cli.md#project-instructions).

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_PROJECT_INSTRUCTIONS` | on | Set to `off`, `0`, `false` or `no` to stop loading project instruction files into the terminal's system prompt. |

## Terminal editor

Ctrl+G in the input, and editing a permanent agent, open the user's editor.

| Variable | Default | Description |
|----------|---------|-------------|
| `VISUAL` | — | Editor command, tried first. It may carry arguments, e.g. `code --wait`. |
| `EDITOR` | — | Editor command used when `VISUAL` is unset or empty. With neither set, the terminal runs `vi`. |
| `TMPDIR` | system temp folder | Where Ctrl+G writes the input for the editor (on Unix, readable only by you). The file is removed when the editor exits. |

## CPU priority

The terminal and desktop apps keep the UI ahead of everything else for the CPU. The UI runs at normal priority; the app's own work (the event loop, the agents' turns, reading and saving records) runs a few nice levels below it; and the commands agents run (`run_command`, build verification, the merge queue's checks), and everything those start, run further below, as do the compute pool's threads. A machine kept busy by builds and tests still leaves the UI and the app what they need to keep up with you. Only Linux keeps a nice level per thread, so elsewhere these do nothing. `aura -p` lowers nothing.

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_AGENT_NICE` | `10` | How many nice levels (0 to 19) below the UI the commands agents run start. `0` lowers nothing, the app's own work included. |
| `AURA_RUNTIME_NICE` | `3` | How many nice levels (0 to 19) below the UI the app's own work runs. Never more than `AURA_AGENT_NICE`. Hooks and MCP servers start at this level too. |

## Builds at once

The desktop app runs at most two builds at a time on your computer, counted across everything it starts: the `cargo` builds, checks, tests and clippy runs of every agent's `run_command`, the merge queue's checks that run here, and its own rebuild of the cloud binary. Each build already uses half the CPUs, so two fill the machine and a third waits for a slot. `scripts/build-cloud-binary.sh` and `scripts/cloud-boot-smoke.sh` take a slot too when you run them yourself. A build that has waited 10 minutes runs anyway, so nothing hangs on a stuck build, and the wait is not part of a command's timeout. The slots are lock files shared by every Aura app you run. Cloud machines, the merge queue runner's jailed checks, the terminal app and `aura -p` are not capped.

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_BUILD_SLOTS` | `2` | How many builds run at once. `0` turns the cap off. |
| `AURA_BUILD_SLOTS_DIR` | `~/.aura/build-slots` | The folder of the slots' lock files. |

At startup the app also no longer rebuilds the cloud binary just because the app itself was rebuilt: `scripts/build-cloud-binary.sh` records the commit it built from next to the binary (`aura.source`), and a binary built from the commit your source tree is still at, with nothing uncommitted, is kept.

## `aura -p` runs

[`aura -p`](cli.md#aura--p-one-prompt-without-the-terminal) reads the variables above too. There, `AURA_TUI_TURN_TIMEOUT` and `AURA_TUI_MAX_TURN_COST_USD` are the defaults for `--max-time` and `--max-cost-usd` and limit the whole run rather than each turn.

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_DATA_DIR` | `./aura_data` in the working directory | Data directory: agent list, record store and session checkpoints. A running terminal holds the store's lock, so give `aura -p` its own directory to run both at once. |
| `AURA_STATE_KEY_FILE` | unset: the OS keychain | Where the key of the data directory's encrypted store is kept. Unset, it is the OS keychain entry `aura/store-key:<id>` (the id is in `<data dir>/.aura-store-id`), or `<data dir>/.aura-store-key` (mode `0600`) on machines without a keychain. Set, only that file is used (64 hex characters, created `0600` on first start), the same format `aura-node` reads. Without the key the store can't be read. An unencrypted store from an older build is encrypted on first start and its plaintext copy deleted. When the keychain is locked at start (gnome-keyring on an auto-login desktop), the app starts anyway, makes no new key and says the keyring is locked; `/unlock-keyring` (Unlock keyring in the `/` menu) shows the keychain's unlock prompt and then opens the store and your agents without a restart. aura never shows that prompt on its own. `aura -p` and `aura db verify` fail with a message naming the action instead. |
| `AURA_HEADLESS_JOB_WAIT` | `10m` | Longest wait for the agent's background jobs after it ends its turn (`90s`, `45m`, `2h`, or a bare number of minutes). Jobs still running then are stopped. |
| `RUST_LOG` | warnings only | Log filter. Logs go to stderr so stdout stays machine-readable. |
| `AURA_EVALS_LIVE` | unset | Set to `1` to let [`evals/long_horizon/run.py`](../evals/long_horizon/README.md) call real models (same as its `--live` flag). |

## Gate

Read once at startup by `GateConfig::from_env` ([`crates/config/aura-config/src/gate/`](../crates/config/aura-config/src/gate/mod.rs)), in the terminal, the desktop app and `aura -p`. A variable set to a value it does not accept (a target or exploration rate that is not a number from 0 to 1, a minimum that is not a whole number of at least 1, or a delegation switch that is not on or off) keeps its own default and logs a warning naming the variable, the value and what it accepts. The other Gate variables and every other `aura-config` setting still apply. See [Gate](cli.md#gate).

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_GATE_TARGET` | `0.85` | Success rate (0–1) a model needs in a category to become its pick. |
| `AURA_GATE_MIN_TRIES` | `10` | Counted outcomes a model needs in a category before its success rate is trusted. At least 1. |
| `AURA_GATE_EXPLORE` | `0.05` | Share of routed turns and subtasks (0–1) sent to a cheaper model instead of the pick (the nearest one not ruled out for the category, else the nearest), to learn how it does. `/compare` always routes with `0`. |
| `AURA_GATE_DELEGATE` | `on` | Applies to the turns the agent leads under Gate (where leading has proven cheaper, or is being explored). `off` (or `0`, `false`, `no`) lets the lead keep its file tools and every command, with delegating only recommended. `on` (or `1`, `true`, `yes`) enforces delegation. Any other value keeps delegation enforced, with a warning. |
| `AURA_GATE_JUDGE` | `on` | Whether a judge model (the strongest Opus you can use) reviews routed work that failed and says whether the model was at fault; only that failure then counts against the model and moves the work to a stronger one. `off` (or `0`, `false`, `no`) makes no judge call: every failure counts and moves up. See [Gate](cli.md#gate). |
| `AURA_GATE_NUDGE` | `on` | Whether a routed turn that changed files without running a test or build is asked once, on the same model, to check its change before it ends (while a stronger model is there to move up to). `off` (or `0`, `false`, `no`) skips it. See [Gate](cli.md#gate). |
| `AURA_GATE_CHECK` | `on` | Whether the harness runs the project's tests (`AURA_DOD_TEST_COMMAND`, else the command its manifest implies) on a routed turn that changed files and still checked nothing; a failure moves the work up as a failed check of the turn's own does. `off` skips it. |
| `AURA_GATE_SUSPECT` | `on` | Whether the judge reviews a routed turn that checked nothing yet looks unfinished (verifiable work that changed no files, a reply that gives up, a turn stopped by its budget or a stall); work it finds unfinished counts against the model and moves up. Needs `AURA_GATE_JUDGE`. `off` skips it. |
| `AURA_GATE_REVIEW` | `log` | What Gate does with a review of routed work that is about to stand: work the classifier found hard, or that raises a sign the attempt log backs, on a model below the strongest tier. `log` asks the reviewer (the model that did the work, or the cheapest standard model for a fast model's work), shows its verdict and writes it to the attempt log without acting on it; `on` also sends work it finds unfinished back to the same model once, and moves it up to a stronger model if it is found unfinished again; `off` (or `0`, `false`, `no`) asks for no review. Needs `AURA_GATE_JUDGE`. See [Gate](cli.md#gate). |
| `AURA_GATE_CRITERIA` | `log` | Whether the acceptance criteria of a routed code turn are written down before the work starts, by the cheapest standard-tier model. With `log` and `on` the model doing the work is shown them, and criteria that ask for output to match exactly rate the work `hard`. `log` reviews work about to stand against them on a sample of turns and only logs the verdict; `on` reviews every such turn and sends work found short of them back to its model once, then up to a stronger one; `off` (or `0`, `false`, `no`) writes none. Needs `AURA_GATE_JUDGE`. See [Gate](cli.md#gate). |
| `AURA_GATE_REVIEW_SAMPLE` | `0.25` | Share of routed turns (0–1) whose work gets a review that is only logged, with `AURA_GATE_REVIEW` or `AURA_GATE_CRITERIA` at `log`; the others skip it. A review Gate acts on (`on`) is always asked. |
| `AURA_GATE_CASCADE` | `on` | Whether work a check verifies (`small_change`, `multi_file_change`, `debugging`) starts on the model it is expected to cost least from, counting the stronger models a failed attempt moves up to. `off` (or `0`, `false`, `no`) routes it like other work, by success rate. See [Gate](cli.md#gate). |

## Cloud agents (boxd)

Any agent can run on its own [boxd](https://boxd.sh) microVM instead of this machine: flip the switch at the right of the footer (`💻 local` / `☁ cloud`), or type `/cloud` and `/local`. The HOST side tab (after PROCESSES) shows the host the agent on screen runs on: this machine's name, OS, addresses, CPU, memory and disk, or the cloud machine's region, size, state, addresses, usage and cost. In project scope it lists every host of the project with its cost per hour.

Settings are read from the environment, which `.env` files can set: the `.env` found from the working directory upward first, then `AURA_HOME/.env` (`~/.aura/.env`), never overriding a variable already set. `aura cloud setup` (or `/cloud setup`) signs in with the `boxd` CLI, mints a key and writes it to `AURA_HOME/.env` with mode `600`. A key added later is picked up the next time cloud mode is used; no restart. `aura cloud status` shows what is loaded, with the key redacted.

| Variable | Default | Meaning |
|---|---|---|
| `BOXD_API_KEY` | unset | boxd API key (`bxd_…`); required for cloud mode. Exchanged for a one-hour token; never sent to a machine. |
| `BOXD_TOKEN` | unset | A boxd token you already hold; wins over the key. |
| `BOXD_BASE_URL` | `https://boxd.sh:9443` | gRPC endpoint (older name: `BOXD_API_URL`). |
| `BOXD_REGION` | Frankfurt | Region for new machines (`nyc` = New York). Changing it leaves existing machines where they are: each placement keeps its machine's region (`AURA_HOME/cloud/placements.json`), and a restarted app asks boxd for the machine there. A placement from before regions were kept is looked for in this region, then in Frankfurt, before its machine counts as gone. |
| `BOXD_ORG` | key's org | Organization to act in. |
| `AURA_CLOUD_SIZE` | `4x16` | Machine size: `1x4`, `2x8`, `4x16` or `8x32` (vCPU × GiB). Falls back one size when the org quota refuses it. |
| `AURA_CLOUD_IDLE_HIBERNATE_SECS` | `300` | Idle seconds before a machine hibernates (disk-only billing, ~100 ms wake). |
| `AURA_CLOUD_IDLE_STANDBY_SECS` | `0` | Idle seconds before standby (memory kept, sub-ms wake); `0` = off. |
| `AURA_CLOUD_ISOLATED` | `1` | Create machines isolated (no in-machine boxd CLI signed in as you). |
| `AURA_CLOUD_FORK_ON_SPAWN` | `1` | Give an agent spawned by a cloud agent a fork of its parent's machine. |
| `AURA_CLOUD_REQUIRE_ZID` | `1` | New cloud work (placing an agent or a member on a machine, starting the build provider) needs a ZID sign-in (`aura login`); signed out, `/cloud` says so. Machines already placed keep running and come home with `/local` either way. `0` lifts the rule, for development only (`docs/aura-in-the-cloud.md` P3). |
| `AURA_CLOUD_PRICE_VCPU_HOUR`, `AURA_CLOUD_PRICE_MEM_GIB_HOUR`, `AURA_CLOUD_PRICE_DISK_GIB_HOUR` | boxd list prices (€0.039, €0.012, €0.00008) | Rates for the live estimate between boxd's meter readings. |

How it works: the first move of a project builds a snapshot holding the finished build, the project's git history at HEAD and a running aura node (rebuilt only when lockfiles, the toolchain or the build command change). A new agent's machine is restored from it and gets the commits made since and the uncommitted changes, never `.env` files, on a branch of its own (below). The agent's record is handed to the machine's node, which becomes its single writer; the app mirrors every entry back into the main RocksDB as the agent works, and always before its machine goes to sleep, together with its session, its trace runs and a patch of its changes (applied by `/local` if the machine was lost). Quitting aura, or a crash, does not stop a cloud agent: its machine finishes the turn, keeping itself awake for up to six hours while it works with no app connected, and idle machines still hibernate. The next time aura starts it follows that turn to its end in the agent's chat and copies back everything its machines did in the meantime. Messages between agents on different machines travel over each node's mesh socket. `/local` (or archiving the agent) seals the node, copies the rest of the record, applies the agent's changes with `git apply --3way` (saving the patch under `AURA_HOME/cloud/<agent>/` if it doesn't apply), fetches its commits and destroys the machine. Cloud agents' turns run on aura-gateway models or on the owner's Claude, ChatGPT and OpenRouter plans (below); Gate routing, `/compare` and local models stay on this machine.

`/cloud machines` lists your account's cloud machines (one per slot), each with its state and the agent recorded on it. A machine with no agent on it that this app doesn't use can still hold a slot; `/cloud destroy-machine <name>` destroys it, through your ZID sign-in, and frees the slot. It refuses a machine with an agent on it (use `/cloud destroy` in that agent's chat), one this app uses, another account's, and any destroy while an agent is moving. Nothing destroys such a machine by itself: the sweep at start leaves your account's machines alone. Both commands say at once that they asked; aura-api can take up to 2 minutes, and the answer comes in the chat. A name your account's list doesn't hold is answered as already gone, or as a machine left without a reservation, which only Aura support can clear.

When a cloud start fails its readiness check because the machine's node can't be reached, the message says why when it can tell: the node's name resolved to a private or local address (a DNS block or captive filter on your network, often a router's security or content filter, is redirecting `*.boxd.sh`), the name didn't resolve, or the connection was refused.

### Plans and several users

Every cloud agent has an **owner**: the user signed in here when it moved to the cloud (a ZID account, or this machine's local profile). Its machine spends that user's plans and only that user can move it back, pull its work, put it to sleep, wake it, kill it, replace it, archive it or send it work; anyone else signed in sees "Placed by Alice; sign in as Alice to manage it", a `☁ Alice` mark in the projects list and a locked footer switch. A machine placed by this computer's local profile, while signed out, stays manageable after a ZID sign-in: that profile is this computer before sign-in, and the machine keeps the plan secrets it was given. Signing out does not manage another ZID user's machines. Machines placed under a zOS user id, before ZID, are not migrated: they belong to nobody signed in now. Agents only see and message agents of the same owner, including that local profile once you are signed in, and a spawned agent forks its parent's machine only when both have the same owner.

A machine never holds a plan token. For each owner aura keeps a boxd secret per plan account, in the key's organization with scope `private-unattached`: `AURA_<owner>_<install>_CLAUDE`, `_CHATGPT` and `_OPENROUTER` for each plan's first account, and `AURA_<owner>_<install>_2_CLAUDE` to `_4_CLAUDE` (and `_2_CHATGPT` to `_4_CHATGPT`) for up to three more Claude and ChatGPT accounts ([Several accounts of a plan](cli.md#several-accounts-of-a-plan)). Each secret is bound to its provider's host (`api.anthropic.com`, `chatgpt.com`, `openrouter.ai`) and replaced in request headers only. A machine's spec lists only its owner's names, so it holds only `bxds_…` placeholders: boxd's egress proxy puts the real token into requests to that host and nowhere else. `<owner>` is 8 hex characters hashed from the user, never their id or email.

A machine's claim names the account behind each of its plan secrets, and its node routes a plan's calls between those accounts as the app does: a conversation stays on its account, and moves to the account with the most usage left when its own reaches a limit. What the node learns is kept in `plan_status.json` in its data directory. An account linked, unlinked or added after an agent moved to the cloud reaches its node before the node's next turn, on the tokens the node holds, so work running there goes on. Each time the app sends a node its routes, the machine is first given every plan secret they name, without a reboot, so a machine created before its owner had the extra secrets reaches every account too. If boxd refuses the change, the app logs it and the node runs on the accounts its machine lists.

The app refreshes every placing owner's tokens once half their lifetime is over, and always 15 minutes before they expire, so a machine left working while the app is closed has hours of its token (about 4 for Claude). It rotates a secret as soon as this app keeps a new token (a refresh revokes the token it replaces, so the machines must not keep sending it), and checks every 30 seconds for tokens another aura process refreshed. A model call refused as revoked refreshes only the token it was sent with; a cloud machine's refusal, which names no token, first asks Claude whether the current token still works, and members held on the refusal carry on by themselves once the tokens are renewed. Rotation keeps the placeholder. A node keeps its connections to the provider open through boxd's proxy, so whenever a secret holds another value the app also sends every awake machine of the owner its routes again, at work or idle, without restarting anything: the node opens new connections for its next model call, and a call still refused with a 401 is tried once more on a new connection. A running member, mid-turn too, so uses the new token on its next model call. A plan the owner has not linked holds `unlinked`, so linking it later (`/login claude`) reaches their running machines at once, and signing out of it revokes it on all of them. Picking a plan model for a cloud agent whose owner has not linked that plan shows "Sign in to Claude (`/login claude`) to use it from cloud agents". The HOST tab's MODELS section shows each plan as linked, with when its token was last synced, or not linked; its Owner fact and the project rows say whose plan and money each machine spends. To remove an owner's secrets by hand: `boxd env rm AURA_<owner>_<install>_CLAUDE` (and the others).

Claude Pro/Max and ChatGPT plans are meant for one person's interactive use: a user's machines share that user's plan limits, and running many may conflict with the provider's terms. OpenRouter keys bill the owner's OpenRouter credits. If this machine is offline longer than a token lives (about an hour for ChatGPT), cloud turns on that plan fail until it is back.

### Preview links

An agent that starts a web app or service publishes its port with `publish_port`, and the HOST tab lists the link (`/links`); a click opens it. Nothing needs setting up: a cloud agent's link is a named boxd proxy the hub opens with the boxd key it already has.

- A cloud link is `https://<proxy domain>/?aura_preview=<token>`. The proxy reaches a gate on the agent's machine that refuses any request without the link's 256-bit token; nobody logs in or types anything: one click on the link (in the HOST tab, or as the agent shared it) opens the app, and the first visit trades the token for an HttpOnly, Secure cookie kept 30 days and drops it from the address. Treat the link like a password: anyone holding it can open the app until the link goes.
- A link goes when the agent unpublishes it, when its port stops answering for about 15 seconds, when the node restarts, and when the machine is recalled, destroyed or replaced. Links are hidden while the machine sleeps.
- HTTP links carry WebSockets and server-sent events. Raw TCP can't be published.
- On this computer a link is `http://localhost:<port>`, with no token.
- Labels are 1-20 of `a-z0-9-`; ports below 1024, the node's port and the gates' ports are refused; a machine holds at most five links.

### GitHub for cloud agents

A cloud agent works in a real clone of its project. The snapshot holds the project's history at the commit it was built from, sent as a `git bundle` rather than a copy of `.git`, so this repository's config, hooks and credentials stay here (a shallow clone can't be bundled: run `git fetch --unshallow` first). A new machine also gets the commits made since and the uncommitted changes, and starts a branch of its own, `aura/<name>-<code>`, at this repository's HEAD. A spawned agent that forks its parent's machine starts its own branch from the parent's. The agent commits with `git_commit`, pushes with `git_push` or `git_commit_push` to its own branch only (pushing any other branch is refused before git runs), and opens pull requests with `gh pr create`.

Pull (the HOST tab's Pull button or `/cloud pull`) and `/local` bring the work back in two ways. The working-tree changes the machine made since the last pull are applied to the project folder, as before. Its commits are fetched into this repository's branch of the same name, fast-forward only. A pull never moves the branch checked out here (it says to switch to another branch and pull again), and it leaves alone a branch here that has commits the agent's branch lacks.

Pushing goes through Aura's GitHub App, the one whose bot (`cypher-asi-aura[bot]`) signs agents' commits. There is one App for everyone: nobody creates an App, a private key or a variable. aura-api, Aura's hosted backend, holds the App's key, and your hub asks it for tokens.

To connect a repository, type `/github connect` in Aura. Aura posts two links in the chat:

1. **Install**: GitHub's page for installing the Aura App. Pick the account and the repositories, then confirm.
2. **Already installed?**: GitHub's authorize page, for an App that is already installed on the account (by you or an owner of the organization).

GitHub sends you back to aura-api, which shows which GitHub account and repositories it is about to link to your Aura account. Press **Connect**. Aura sees the link within a few seconds and says which repositories are connected. `/github` shows the link and its repositories, and `/github disconnect` removes it. When an organization needs an owner to approve the App, GitHub sends the owner a request. Run `/github connect` again once it's approved.

Your hub asks aura-api for a token when it needs one: as you, with your ZID sign-in, on this computer; or with its hub token (scope `hub:github`) on a cloud hub. aura-api mints the token only while your linked GitHub account can push to the repository. It checks this live, every time it mints, so access you lose on GitHub stops working at once. A cloud hub granted before this change lacks the `hub:github` scope, and its pushes say so until its access is renewed. In the Aura app on your computer, right-click a channel's coordinator that runs in the cloud and choose **Renew cloud hub access**; the coordinator's chat says when it's done, and the hub's next push has GitHub access. The app also renews it on its own when you connect GitHub there, or flip a coordinator's switch to Cloud. Renewing extends the hub's grant with your sign-in (aura-api adds the scopes a new grant gets); a grant that was revoked or has expired can't be renewed, and the hub has to be made again. In the terminal app, `/cloud renew-hub` does the same, and `aura cloud grant-hub` grants a hub's key anew.

| Variable | Default | Meaning |
|---|---|---|
| `AURA_GITHUB_APP_ID` | unset | Self-hosting only: an App of your own, whose key this machine holds, instead of Aura's App through aura-api. The App's client ID (`Iv23li…`) or numeric App ID. |
| `AURA_GITHUB_APP_PRIVATE_KEY_PATH` | unset | Self-hosting only: that App's private key (PEM), read on this machine only; `~` expands. |

A machine never holds the key or a token. The hub mints a one-hour installation token limited to the project's one repository and the permissions below. It stores the token as a boxd secret named `AURA_GH_<install>_<repo>` (`<repo>` is 8 hex characters hashed from `owner/name`), bound to `github.com` and `api.github.com` and replaced in request headers only. The machine's git credential store and `gh` config hold only the secret's `bxds_…` placeholder, and boxd's egress proxy puts the real token into requests to GitHub. Tokens are minted again 30 minutes before they expire and the secret is updated in place, so running machines keep pushing for at least half an hour after the app closes. Commits, pushes and pull requests are by `<app-slug>[bot]`.

Before the repository is connected, or while the App isn't installed on it, the secret holds `unlinked`. The agent still commits on its branch and pulls still bring the commits back. A push fails, though, saying to run `/github connect`, or showing the App's install link when the App isn't on the repository. A project with no `origin`, or one not on GitHub, gets no secret and no remote on the machine. The HOST tab's GIT section shows the agent's branch, the tip last fetched here, the repository and the state of its token.

### Only the merge queue lands on `main`

Members and the merge queue runner push with tokens from the same App, so a ruleset's bypass list can't tell them apart: a bypass list names an App, not a token. They differ in their permissions instead:

| Token | Permissions | Held by |
|---|---|---|
| Member (an agent's) | Contents and Pull requests write | The agent's machine (`AURA_GH_…`) |
| Runner's (land) | A member's, plus **Commit statuses** and **Workflows** write | The runner's machine only (`AURA_GHQ_…`) |
| Read | Contents read | The build provider |

`main` requires the commit status `aura/merge-queue`, and the requirement is pinned to the Aura App. Only the runner's token can post that status. Before the queue fast-forwards `main` to a tested merge, it pushes that merge to `aura-merge-queue/main` and posts success on it. A commit made any other way has no such status, so GitHub refuses it on `main`. That covers a member's `git push origin HEAD:main` from its shell, a pull request merged through `gh api`, and a person's push. A status posted by a person or by GitHub Actions doesn't count, because of the App pin. Nobody is on the bypass list.

To protect a connected repository, type `/github protect` in its channel (`/github protect <branch>` for a target other than `main`). aura-api creates the ruleset "Aura merge queue" itself, or updates it. The ruleset requires `aura/merge-queue` from the Aura App, blocks force pushes and restricts deletions. aura-api does this only for an admin of the repository, and only when the App's installation grants **Administration** and **Commit statuses** write. Otherwise it answers with the one step to take yourself. That step is either to accept the App's permission request on the account, or to add the same ruleset at the repository's Settings → Rules → Rulesets.

### Why one App, and not a second one for the runner

An earlier design gave the runner an App of its own (`AURA_GITHUB_RUNNER_APP_*`), the only identity a ruleset let past. It needed everyone to create a second App and keep its key. The required status gives the same guarantee with the App Aura already has, and it needs no bypass actor, so no identity at all can update `main` around the queue. That also covers a stolen member token and the repository's own admins, until they edit the ruleset. It costs one extra push per landing, the push to `aura-merge-queue/<target>` that lets GitHub take the status. The repository's workflows run on pushes to `main` only, so that push starts no CI.

The limit: a person with push access who signs in to Aura could have aura-api mint a runner's token and post the status by hand. That needs the same access as queueing the change, and every status names who posted it.

### Where a token's permissions come from

The App's installation decides them, together with what the linked GitHub account may do on the repository. The user's own GitHub login (`gh auth login`, the Integrations panel's token) is used only by the REPO tab on this machine. An agent's mint asks for contents and pull requests write. The merge queue runner's also asks workflows and commit statuses write. When the installation hasn't granted one of those two, GitHub refuses the request (422, "The permissions requested are not granted to this installation"), and the token is minted again without it. Every other push keeps working. Without Workflows, a change to `.github/workflows/` is refused. Without Commit statuses, a protected `main` refuses every landing, and the queue holds with that reason.

The Aura App's own settings on GitHub need these repository permissions: **Contents**, **Pull requests**, **Workflows**, **Commit statuses** and **Administration**, all read and write, plus **Metadata** read. The **Callback URL** is `https://api.aura.ai/v1/github/callback`, and **Request user authorization (OAuth) during installation** must be on. aura-api holds the App's id, private key, client id and client secret (`repos/aura-api/README.md`, "GitHub").

Giving agents a newly approved permission:

1. Add it to the App (Developer settings → GitHub Apps → the App → Permissions & events).
2. An owner of each account the App is installed on accepts it: GitHub asks by email, and the installation's page (Settings → GitHub Apps → the App → Configure) shows "Review request". Until then, tokens don't have it. Check that the installation covers the repository (all repositories, or this one selected).
3. Tokens already minted keep the permissions they were minted with. The next mint has the new one: restart Aura to mint at once, or wait for the next renewal, at most 30 minutes.

If GitHub refuses a workflow push, start with the credential **GitHub named**. A PAT or OAuth rejection is not evidence about the hub's App. For a suspected hub-issued GitHub App token, find the successful mint for the repository and time in the hub's INFO logs. Compare `workflows_requested` (`none` when the installation refused it for that mint), `workflows_installation_lookup` (last observed installation permission, possibly cached), and `workflows_effective` (that token's mint response). `unknown` is not a denial. App settings alone prove neither installation approval nor the token used by Git. Check for pending installation approval and a fresh mint before retrying an intended workflow change; don't print credentials to debug them.

## Database (Postgres)

The canonical database, a Postgres server on PlanetScale (`docs/postgres-migration.md`). Only shadow mode stores anything there yet (below). `aura db check` connects, runs `SELECT version()` and prints the server's version; it warns when the role is a superuser or has `BYPASSRLS`, since row-level security doesn't bind such a role. `aura db migrate` applies the schema's migrations that the database doesn't have yet; on PlanetScale, run it on the `dev` branch first. `aura db verify [--dir <data dir>]` compares the copy shadow mode made of every agent's record with the local store (data dir: `--dir`, else `AURA_DATA_DIR`, else `./aura_data`) and prints one line per agent: match, behind (not synced yet), mismatch at entry N, ahead, or only in Postgres. Then one line per store copied besides the record (those `docs/postgres-migration.md` section 7.1 lists as copied): match, behind (rows still to sync) or bad rows, with a summary. It exits non-zero on a mismatch, an agent ahead or only in Postgres, a store with a bad row, or a read error. It needs a ZID sign-in, writes nothing, and may run while the app does.

Put `DATABASE_URL` in `~/.aura/.env` (`chmod 600`), or in the repo's `.env` for development. Both are gitignored, and every aura binary reads them. Copy the PlanetScale string from the database's **Connect** page and keep its `sslmode=verify-full`:

```sh
DATABASE_URL=postgresql://<user>:<password>@<host>.<region>.psdb.cloud:5432/<database>?sslmode=verify-full
```

For a local Postgres, run `docker compose -f repos/aura-db/dev-postgres/compose.yaml up -d` and use `DATABASE_URL=postgres://aura:aura@127.0.0.1:5432/aura` (`repos/aura-db/dev-postgres/README.md`).

Connection strings never reach the commands aura starts. `DATABASE_URL`, any name ending in `_DATABASE_URL`, and the `AURA_DB_*_URL` variables (`AURA_DB_TEST_URL`, `AURA_DB_TEST_ADMIN_URL`) are read from the environment aura started with and from the `.env` files into aura's memory, then taken out of its environment. So agents' shells, tool runs and your terminal in the app don't inherit them. The other `AURA_DB_*` settings hold no secret and are passed on as before. The live Postgres tests therefore don't find `AURA_DB_TEST_URL` in an agent's shell. Set it on the command when you mean to run them, as the merge queue does.

| Variable | Default | Description |
|----------|---------|-------------|
| `DATABASE_URL` | unset | The Postgres connection string. Its user and password are never logged or printed: output shows `postgres://***@host:port/database`. |
| `AURA_DB_MAX_CONNECTIONS` | `10` | Most connections the pool opens. |
| `AURA_DB_MIN_CONNECTIONS` | `0` | Connections kept open while idle. |
| `AURA_DB_CONNECT_TIMEOUT_SECS` | `10` | Longest a connect takes. |
| `AURA_DB_ACQUIRE_TIMEOUT_SECS` | `10` | Longest a caller waits for a free connection. |
| `AURA_DB_IDLE_TIMEOUT_SECS` | `600` | How long an idle connection is kept. |
| `AURA_DB_STATEMENT_TIMEOUT_MS` | `30000` | Longest one statement runs, set on every connection. |
| `AURA_DB_MODE` | `shadow` | Unset is `shadow`. `off`: nothing goes to Postgres. `shadow`: everything is still written and read locally, and a background sync copies each agent's record to Postgres, sealed; a failed sync only logs and retries. `read`: what `shadow` does, and the app's reads of agents' records (opening an agent, its chat, the side panels and lists) come from Postgres for the entries this run has verified there, falling back to the local store on a timeout (500 ms), a database error or a row that isn't right; after a timeout or a database error Postgres reads pause for 30 seconds. Each agent's whole record is compared once per start before it is trusted, a full background read of both sides. Writes, the kernels and `aura -p` stay local. `primary`: what `read` does, once this run's comparison of every agent's record comes back clean (as `aura db verify`; else a warning, and the run stays in `read`), with Postgres the record's truth. An agent another device writes, or that Postgres is ahead on or disagrees with, is read-only here: its commits are refused and its turns don't start. While the database is offline, commits wait locally and the header says how many; at 50,000 waiting, new turns don't start. The writer id is kept in `<data dir>/.aura-db-writer`. Shadow, read and primary mode run in the terminal and desktop app (not `aura -p`), need a ZID sign-in (your personal organization, keyed by your ZID identity, is the tenant), and sync every five seconds; the stores besides the record (those `docs/postgres-migration.md` section 7.1 lists as copied) every 30 seconds, and primary starts only when they verify too. |

## Node runtime

| Variable | Default | Description |
|----------|---------|-------------|
| `AURA_DATA_DIR` (alias `DATA_DIR`) | OS local app data `aura/node`; `./aura_data` fallback | Data directory for RocksDB and workspaces. |
| `AURA_LISTEN_ADDR` (alias `BIND_ADDR`) | `127.0.0.1:8080` | HTTP bind address. |
| `SYNC_WRITES` | `false` | Sync RocksDB writes (`true` / `1`). |
| `RECORD_WINDOW_SIZE` | `50` | Kernel context record window. |
| `AURA_PROJECT_BASE` | — | Remaps incoming project paths to `{base}/{slug}` (remote VM mode). |
| `AURA_STORAGE_URL` | `https://aura-storage.onrender.com` | Aura Storage service URL. |
| `AURA_NETWORK_URL` | `https://aura-network.onrender.com` | Aura Network service URL. |
| `AURA_OS_SERVER_URL` (alias `AURA_SERVER_BASE_URL`) | `http://127.0.0.1:19847` on loopback binds, else unset | Routes spec/task/project/log writes (and the cross-agent `send_to_agent` hook) through `aura-os-server`. Installed tools may call its origin even on a local or private address; every other installed-tool URL must resolve to public addresses. |
| `AURA_ALLOW_UNRESTRICTED_FULL_ACCESS` | `false` | Operator ceiling letting FullAccess sessions bypass command allowlists. Mirrors `--allow-unrestricted-full-access`. |
| `AURA_NODE_REQUIRE_AUTH` | `false` on loopback, always on otherwise | Enable the bearer-token gate on a loopback node (see below). |
| `AURA_NODE_AUTH_TOKEN` | — | Shared-secret bearer token used when auth is on. Required when the node listens beyond loopback. |

## Authentication

On a loopback listener with `AURA_NODE_REQUIRE_AUTH` unset or `0`, the node accepts requests without an `Authorization` header.

Set `AURA_NODE_REQUIRE_AUTH=1` to require a shared-secret bearer token on every route except `/health` (missing or wrong tokens get `401`). The node then:

1. Resolves the token from `AURA_NODE_AUTH_TOKEN`, then `$AURA_DATA_DIR/auth_token` (mode `0600` on Unix), then mints a 32-byte hex value and prints it to stderr on first run.
2. Attaches `require_bearer_mw` to the protected routes, and checks again inside `/stream/:run_id`.
3. Prints the embedded TUI API server token to stderr so a browser or `curl` can use it.

A node that listens beyond loopback (`AURA_LISTEN_ADDR=0.0.0.0:...`) always requires the token, whatever `AURA_NODE_REQUIRE_AUTH` says. It takes the token only from `AURA_NODE_AUTH_TOKEN` and refuses to start without it; it never mints a token or reads `$AURA_DATA_DIR/auth_token`. A cloud node takes only its hub's claim tokens.

`AURA_SWARM_INTERNAL_TOKEN` is accepted only on `POST /v1/processes/{id}/trigger`.

`/ws/terminal` and `/ws/preview/tcp/{port}` exist only in builds with the `local-shell` feature (on by default; `--no-default-features` builds, including the cloud binary, drop it), and are mounted only on a loopback, non-cloud node.
