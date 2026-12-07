# Integrations

An integration is how aura talks to one external service: GitHub, boxd,
RunPod, Vercel, and so on. Before this there was no shared way to do it.
Each service had its own credentials, config, status and UI, or none.
`crates/engine/aura-engine-integrations` is now the one standard way to
plug in a service.

## What existed before

| Service | Credentials | Config | Agent tools | Status / health | UI |
|---|---|---|---|---|---|
| GitHub (local) | `gh` CLI login, or `GH_TOKEN`/`GITHUB_TOKEN`, read in `aura-app/src/event_loop/repo/github.rs` (`Api::from_env`) | none | git tools in `aura-exec-tools/src/git_tool`, not GitHub's API | the REPO tab says "Sign in with gh auth login…" on failure | REPO tab only |
| GitHub (cloud) | GitHub App key path in `.env` (`AURA_GITHUB_APP_*`, `aura-config/src/cloud`); per-repository installation tokens kept as boxd host-bound secrets (`aura-engine-cloud/src/github`, `repos.rs`) | `.env` | `git_ship` and pushes on machines | none | none |
| boxd | `BOXD_API_KEY` or `BOXD_TOKEN`, written in plain text to `~/.aura/.env` by `aura cloud setup` (`aura-config/src/cloud/credential.rs`) | `.env` (`BOXD_API_URL`, ...) | none | `aura cloud status` (CLI only) | cloud mark on agents |
| Model plans (`aura auth`) | `aura-auth` vault: OS keychain, plain `0600` fallback file (sealed since; see "Linked plans without a keychain") | `auth/index.json` | none | `aura whoami` | header dot |
| Trusted integrations (Notion, GitHub, Linear, Slack, Brave, Resend, Google) | sent per request by aura-os in `installed_integrations` / `installed_tools` (`aura-core-types` `InstalledToolRuntimeIntegration`), run by `aura-exec-tools/src/resolver/trusted` | aura-os | yes, behind the kernel's `integration_gate` | none | none |
| Plugin connectors | `aura-plugin` manifest `connectors` (id and endpoint only) | `config.toml` | none (registry only) | none | `aura plugins list` |

So aura had no list of the services it talks to, and no shared
credential path: boxd's key sat in plain text. There was no common
health check and no panel.

## The model

```mermaid
flowchart LR
    M[Manifest] --> I[Integration trait]
    I --> R[Registry]
    S[(SealedSecrets<br/>secrets.sealed)] --> R
    C[(config.json)] --> R
    R --> P[Integrations panel]
    R --> T[IntegrationTool<br/>id_tool]
    T --> K[agent kernels]
```

An integration is two things:

- **A [`Manifest`]** (`src/manifest.rs`), everything known without a call:
  - `id: IntegrationId`: `[a-z0-9-]{1,32}`, starting with a letter. It
    names the stored secret, the settings and the tools' prefix.
  - `name`, `icon` (one glyph), `description` (one line), and `provides`
    (short phrases for the panel). The Integrations panel no longer draws
    `icon`: a row is the status dot and the name. The field stays for
    front ends that want a glyph; nothing in aura reads it.
  - `auth: AuthKind`, one of:
    - `None`;
    - `ApiKey(KeyAuth { label, env, hint })`, a key the user pastes and
      that is also read from `env` variables;
    - `CliLogin { program, login, token }`, a CLI sign-in such as
      `gh auth login`, optionally also taking a token;
    - `OAuth { authorize_url, scopes }`, declared only for now.
  - `config: Vec<ConfigField { key, label, kind, required, default, advanced }>`
    (`ConfigField::new` sets the common defaults), where `kind` is `Text`,
    `Url`, `Bool`, `Choice(..)` or `Number { min, max, integer }`. Values
    are checked against their kind when set. An `advanced` field (an API
    URL override, say) is hidden in the panel until it is set.
  - `tools: Vec<ToolSpec { name, description, input_schema, effect, timeout }>`,
    where `effect` is `Read`, `Write`, `Spends` or `Destroys`. `timeout`
    replaces the registry's limit for that tool (a job that waits for its
    result).
  - `cloud: CloudDelivery`, either `Never` (the default) or
    `HostBound { env }` (see below).
- **An [`Integration`]** (`src/integration.rs`), a trait:
  - `manifest()`;
  - `status(&ctx) -> Status`: `Connected { via }`, `NotConnected { hint }`
    or `Misconfigured { why }`. It is local and quick, with no network.
    The default, `default_status`, is "connected when a credential is
    there", and says where the credential came from;
  - `health(&ctx) -> Result<HealthReport { summary, detail }>`: one real call that proves the
    credential and config work. It is the panel's **Test**, and what
    **Connect** runs before storing anything;
  - `call_tool(&ctx, tool, args) -> Result<Value>`: runs a tool by its
    local name.

`IntegrationContext` (`src/context.rs`) is what each call gets:

- `secret()` and `secret_source()`: the stored credential, else the first
  of the manifest's env variables that is set;
- `config(key)`: values with their defaults filled in;
- `http()`: a shared `reqwest` client;
- `timeout()`, `timed(fut)` and `send(request)`. `send` applies the
  timeout, reads the response as JSON, and turns a non-2xx status into
  `IntegrationError::Http` carrying only the service's own `message` or
  `error` field, cut to 200 characters. Network errors drop the URL.

The **[`Registry`]** (`src/registry.rs`) holds every integration and does
the rest the same way for all of them:

| Method | What it does |
|---|---|
| `add` | Register one; a duplicate id is refused |
| `list`, `get` | Manifests in the order added; one by id |
| `status`, `views` | Status within the time limit; the panel's `IntegrationView`s (manifest, status, config values, access, whether a credential is stored) |
| `check(id)` | A `Check`: the status and whether a credential is stored, read at once under one time limit (a hung store read included). Never fails: what went wrong is a `Misconfigured` status |
| `config_values(manifest)` | Each setting with its value or default, from memory (no IO) |
| `test` | The health check |
| `connect(id, secret)` | Runs the health check **with the new secret**, and only stores it, sealed, when the check passes |
| `configure(id, key, value)` | Checks the value against its field; an empty value clears it |
| `disconnect(id)` | Removes the **stored** credential only. One from the environment or a CLI login stays, and the status says so |
| `set_access(id, Access)` | `AllAgents` (the default), or `Only { agents, channels }` |
| `tools_for(agent, channel)` | The `IntegrationTool`s this agent gets |
| `call(id, tool, args, caller)` | Checks access and connection again, then runs the tool within its time limit |

`IntegrationError` (`src/error.rs`) uses `thiserror` and always carries
the integration id. Variants include `NotConnected`, `Timeout { after }`,
`Http { status, message }`, `Network`, `UnknownTool`, `BadArgs`,
`BadConfig`, `Denied` and `Store`. No variant carries a credential.

### Agent tools

- An agent sees each tool as `<id>_<tool>`, with `-` turned into `_`. For
  example, `runpod` + `list_pods` becomes `runpod_list_pods`.
- `IntegrationTool` (`src/tools.rs`) implements `aura-exec-tools`'s
  `Tool`, so it registers on an agent's `ToolExecutor` like any built-in.
- Each agent's executor gets the tools its `Access` allows when its
  kernel is built, connected or not. The model is offered them each turn
  only while the integration is connected (`Integrations::tool_definitions`,
  appended to the turn's tool list), so one connected mid-session shows
  up on the next turn. Every call checks connection and access again, so
  a disconnect or an access change takes effect at once.
- The `effect` decides the mode gate and the approval prompt
  (`Integrations::tool_classes`, fed into `PolicyConfig::tool_classes`
  and `modes::user_defaults`):
  - `Read` tools are invocations, like `web_search`: they run in agent,
    plan and ask mode, and don't ask at any approval level.
  - `Write`, `Spends` and `Destroys` tools are network calls: agent mode
    only, and they ask under `ask` and `strict`.
  - A built-in tool's own class always wins; a name in neither is a
    network call.

### Credentials

- **In the vault.** Since phase V2 of `docs/render-network-and-vault.md`,
  the app keeps each credential in the local store's vault
  (`aura-store-vault`) as the entry `integration.<id>`, through
  `VaultSecrets` (`src/vault_secrets.rs`). An agent's tool call reads it
  through the entry's policy (its integrations, then agents and
  channels); the user's Test, Connect and status check only the
  integration. Every use, change and refusal is audited, without the
  value.
  - On the first start with a vault, `secrets.sealed` is moved in: each
    credential is written, read back and compared, then the file is
    renamed `secrets.sealed.migrated` (kept for one release). A failure
    keeps the file in use for that session, and the next start retries.
  - `aura cloud status` reads the vault through a read-only RocksDB
    secondary beside the running app; those reads aren't audited.
- **Before the vault, or without a sealed store.** `SealedSecrets` (`src/secret.rs`) keeps every
  integration's credential in one file,
  `<data_dir>/integrations/secrets.sealed`. The file holds a JSON map of
  id to secret, inside the local store's AES-256-GCM envelope
  (`aura-store-db`'s `SealCipher`).
  - The key is the local store's own (#93): it lives in the OS keychain
    entry `aura/store-key:<store id>`, or in `AURA_STATE_KEY_FILE`.
  - The file is replaced atomically (temp file, then rename) and is
    `0600` on Unix.
  - A file that isn't sealed, or doesn't open with the key, is an error.
    It is never read as empty and overwritten.
- **Never logged.** `Secret` wraps `Zeroizing<String>`, and its `Debug`
  and `Display` print `…`. Tracing records ids only.
- **Non-secret settings** (config values, access) go in
  `<data_dir>/integrations/config.json`.
- **Off the async threads:** all store IO runs in `spawn_blocking`.

### Cloud machines

A credential reaches a cloud machine only when its manifest says
`CloudDelivery::HostBound { env }`, and then never as the real value:

- The hub sets the credential as a boxd **host-bound secret**, as it
  already does for GitHub App repository tokens (`aura-engine-cloud/src/repos.rs`)
  and plan tokens (`plans.rs`).
- The machine's `env` holds only boxd's placeholder. boxd swaps in the
  real value on the machine's outbound requests to the service's host,
  so the credential never sits on the machine and can't be read there.

`Never`, the default, sends nothing. boxd's own key always stays on the
hub.

An integration's **tools** can reach cloud agents without its
credential (phase C2 of `render-network-and-vault.md`): with
`Manifest::cloud_tools` set to `CloudTools::OnHub`, the hub lists its
tools in each cloud turn's run request, the machine sends every call to
the hub over the mesh, and the hub runs it through
`Registry::call_from_cloud`, with the credential, Access and limits it
already has. Runpod is `OnHub`; the rest are `Never`, the default.
Each call is audited in the vault as a cloud `use`, and each refusal as
a `deny`.

### Time limits

- Status, health checks and tool calls default to 10 seconds
  (`DEFAULT_TIMEOUT`, set with `Registry::with_timeout`).
- A tool can set its own limit (`ToolSpec::timeout`).
- Running past the limit is `IntegrationError::Timeout`. A status that
  runs past it shows as `Misconfigured` instead of hanging the panel.

## GitHub and boxd

The first two integrations live in `src/builtin/` and are listed by
`builtin(BuiltinOptions { github_app })`. Neither changes how its service
works today: each only describes what aura already uses, checks it, and
adds a sealed place for a token or key entered in the panel.

| | GitHub (`github`) | boxd (`boxd`) |
|---|---|---|
| Sign-in | `CliLogin { gh auth login }`, or a token (`GH_TOKEN`, `GITHUB_TOKEN`, or stored) | `ApiKey` (`BOXD_TOKEN`, `BOXD_API_KEY`, which `.env` sets at startup, or stored) |
| Status (local) | A token (stored, then env), else `gh auth token` succeeding, run with a time limit and its output dropped. It adds "GitHub App set for cloud pushes" when `AURA_GITHUB_APP_*` is set | A key from the store or the environment |
| Test | `GET <api_url>/user`, else `gh api user` | An API key (`bxd_…`) is exchanged at `<console_url>/api/v1/auth/token`, as cloud mode does; a `BOXD_TOKEN` is used as is |
| Config | `api_url` (default `https://api.github.com`) | `console_url` (default `https://app.boxd.sh`) |
| Tools | none yet | none |
| Cloud | `Never`: the GitHub App's installation tokens still reach machines through `aura-engine-cloud` (host-bound secrets) | `Never`: boxd's key stays on the hub |

### In the app

`aura-app/src/integrations/` owns the process's `Registry`:
- It opens right after the local store, whose key it seals with. When the
  key can't be read, credentials are kept in memory for the session, with
  a WARN; they are never written in plain text.
- Kernels are built synchronously, so the service keeps a snapshot of
  which integrations are connected (`refresh`, at startup and after every
  change). Each agent's executor gets the tools that snapshot and the
  agent's `Access` allow. Each call checks both again.
- The REPO tab reads GitHub's stored token after `GH_TOKEN` and
  `GITHUB_TOKEN`.
- **Cloud mode uses boxd's stored key** (`integrations/cloud.rs`). When
  the hub starts, the key stored in the panel wins. Without one, cloud
  mode uses `BOXD_TOKEN`, then `BOXD_API_KEY`, from the environment or a
  `.env` file, as before. The stored key wins because it is the one boxd's
  status and Test already use, so the key that passes Test is the one
  cloud mode starts with. The log says which source it took (`Cloud
  mode's boxd key`, `source = …`), never the key. `aura cloud status`
  prints the source too, and `aura cloud setup` and `/cloud setup` stop
  when the panel already holds a key. The key is the hub's own credential
  for boxd's API; no machine gets it.

### Linked plans without a keychain

When the OS keychain is missing, `aura-auth`'s vault falls back to a
file per secret: the zOS session (`~/.aura/credentials.json`) and each
linked plan's tokens (`~/.aura/auth/secrets/<link>.json`). These files
are now sealed with the same `SealCipher` as the local store (#93).

- **The key** is in `AURA_STATE_KEY_FILE` when that is set (the local
  store's and `aura-node`'s key file). Otherwise it is in
  `~/.aura/auth/vault.key`, created `0600` the first time a token is
  sealed.
- **A plain file from before** is sealed on its first read:
  1. The sealed copy is written next to it (`<file>.sealing`).
  2. The copy is read back and opened to the same token.
  3. Only then is the copy renamed over the plain file.

  If any step fails or is cut off, the plain file stays and still signs
  in, and sealing is tried again on the next read.
- **A sealed file whose key is missing or different** is an error naming
  the key file. It is never treated as signed out, and nothing overwrites
  it.
- **What it protects:** the key file sits on the same disk as the
  tokens. That keeps the tokens out of plain-text files, and out of
  backups and logs of those files. It doesn't keep them from the user's
  own account. The local store's key, when it falls back to
  `.aura-store-key`, stays as it is: sealing one key with another kept
  beside it would add nothing.

## The Integrations panel

The plug icon `🔌` in the agents panel's header, just left of BENCH's
wrench, opens INTEGRATIONS in the terminal and in the desktop app. It
uses the same icon cell, tooltip and active state as BENCH.

- **Each row** is one line: the shared `StatusDot` (`aura-ui-widgets`, as
  MEMBERS and QUEUE draw it) for its state, `Ok` connected, `Off` not
  connected, `Failed`, `Busy` while a Connect or Test runs, or `Waiting`
  (a quiet muted `●`) while its status is still being checked
  (`IntegrationState::Checking`), then its
  name, lined up with the names of the other lists. No glyph of its own. ↑/↓ move the highlight.
- **Its menu** opens with Enter, a click or a right click on the row, as
  a project's or an agent's does. It offers only what applies:
  **Connect** for an integration with a key or a CLI login, **Settings**
  when it has settings, **Test**, and **Disconnect** once it is connected
  or holds a stored key.
  - Connect asks for the key in the input, masked. Ctrl+V, or a right
    click in the input box, pastes it from the clipboard on one line. A
    CLI login says what to run instead.
  - Settings opens a submenu of the settings, each with its current
    value. Picking one asks for its new value in the input.
  - What an action said (`signed in as octocat`, `401: Bad credentials`)
    shows once as a notice, an error when it failed, in the window or tab
    that ran it.
- **The wiring:** `UiCommand::SetIntegrations` carries `IntegrationView`s
  (`aura-ui` `events/views/integrations.rs`), and `UiEvent::Integration
  { id, action }` carries the action. `IntegrationAction`'s `Debug` hides
  a Connect's key. aura-app runs each action off the event loop
  (`integrations/ui.rs`) and sends the list back at once, built from what
  it holds in memory (`integrations/panel/`): no IO, so the tab shows its
  rows the moment it opens. Then every integration is checked
  (`Registry::check`), each in its own task, in parallel and under the
  time limit, and the list goes out again as each check comes back, so a
  slow, failing or panicking one holds up none of the others; a row not
  checked yet is `Checking`. The checks are kept for the life of the
  process (the startup refresh fills them), so a tab opened again shows
  the last known states at once. Lists go out in the order they are
  taken, and a check never replaces one started after it. The connected
  snapshot is taken from those checks, and the commit-credit lookup (a
  network call) runs last, after the panel has filled in. Each view carries the note its last action left: what it
  said, whether it worked, and a `seq` counting the actions finished in
  the session, so a front end tells a new note from one it has shown.
- **Code:** terminal `app/apps/integrations.rs`,
  `renderer/agents/integrations.rs`, the menu in `app/context_menu/`;
  desktop `chrome/glyphs.rs` `plug`.

## How to add an integration

1. **Write the manifest and the trait.** In a module of your own, either
   in this crate (`src/builtin/<id>.rs`) or in a crate that depends on
   it:

   ```rust
   use aura_engine_integrations::*;

   pub struct Vercel { manifest: Manifest }

   impl Vercel {
       pub fn new() -> Result<Self, IntegrationError> {
           let mut manifest = Manifest::new(IntegrationId::new("vercel")?, "Vercel");
           manifest.icon = "▲".into();
           manifest.description = "Deployments and preview URLs".into();
           manifest.provides = vec!["deployments".into()];
           manifest.auth = AuthKind::ApiKey(KeyAuth {
               label: "Token".into(),
               env: vec!["VERCEL_TOKEN".into()],
               hint: "vercel.com/account/tokens".into(),
           });
           manifest.tools = vec![ToolSpec {
               name: "list_deployments".into(),
               description: "List recent deployments".into(),
               input_schema: serde_json::json!({"type": "object", "properties": {}}),
               effect: ToolEffect::Read,
               timeout: None,
           }];
           Ok(Self { manifest })
       }
   }

   #[async_trait::async_trait]
   impl Integration for Vercel {
       fn manifest(&self) -> &Manifest { &self.manifest }

       async fn health(&self, ctx: &IntegrationContext) -> Result<HealthReport, IntegrationError> {
           let token = ctx.require_secret("add a Vercel token")?;
           let me = ctx.send(ctx.http().get("https://api.vercel.com/v2/user")
               .bearer_auth(token.expose())).await?;
           Ok(HealthReport::new(format!("signed in as {}", me["user"]["username"])))
       }

       async fn call_tool(&self, ctx: &IntegrationContext, tool: &str, args: serde_json::Value)
           -> Result<serde_json::Value, IntegrationError> { /* match tool { .. } */ }
   }
   ```

2. **Use the context for every call.** Send through `ctx.send` (or wrap
   other work in `ctx.timed`), so the call has a time limit and its
   errors carry no secret. Never log `Secret::expose()`, and never put it
   in an error or a tool result.
3. **Register it** in the app's registry, next to GitHub and boxd. You
   don't write any storage code: the panel's Connect, Configure, Test and
   Disconnect, the sealed storage, access and the agent tools come with
   the registry.
4. **Cloud:** leave `cloud: CloudDelivery::Never` unless agents on cloud
   machines must call the service themselves. If they must, use
   `HostBound { env }` and say why in the manifest's module docs.
5. **Test it** with a fake service the way
   `tests/registry.rs` does:
   - Connect refuses a bad key and stores a good one;
   - Test times out;
   - tools only reach allowed agents.
6. **Add a changelog fragment** in `changelog.d/`.

## Runpod

The tools live in `aura-exec-tools/src/runpod`; the adapter
(`aura-engine-integrations/src/builtin/runpod.rs`) puts them on this
model, so Runpod is in the Integrations panel and agents get its tools
once it is connected.

Runpod rents GPUs by the hour (pods) and by the second (serverless
endpoints). The Runpod tools let agents find GPUs, start and stop pods,
read their logs and run serverless jobs, over the
[Runpod REST API v2](https://docs.runpod.io/api-reference-v2/overview)
and the serverless job API.

### The key

Create an API key on Runpod's
[Credentials page](https://console.runpod.io/user/settings) and add it
under Integrations > Runpod. It is kept in the integration secret storage,
not in a plain file. Without one there, the tools read `RUNPOD_API_KEY`,
the variable Runpod's own CLI uses. The key is only sent as the
`Authorization` header: it never appears in logs, errors or tool output.
The health check calls `GET /v2/account` and shows whether the key works.

### Tools

| Tool | What it does | Kind |
| --- | --- | --- |
| `runpod_list_gpu_types` | GPU types with memory, price per GPU per hour and availability | read |
| `runpod_list_pods` | Your pods with status, GPU, cost per hour and uptime | read |
| `runpod_get_pod` | One pod, with image, ports, SSH command and env variable names | read |
| `runpod_pod_logs` | The latest log lines of a pod (at most 500) | read |
| `runpod_balance` | The account balance | read |
| `runpod_job_status` | Status and output of a serverless job | read |
| `runpod_create_pod` | Create and start a pod | spends |
| `runpod_pod_action` | Start, stop or restart a pod | spends (start) |
| `runpod_run_job` | Run a job on a serverless endpoint, waiting for it or not | spends |
| `runpod_terminate_pod` | Delete a pod and its disk | destroys |

The read tools run without asking, and in plan and ask mode too. Under
the `ask` and `strict` approval levels the spending and destroying tools
ask before they run, and they run in agent mode only. Every request times out (20 s, or the job wait
for `runpod_run_job`), and every result is capped at 32 KiB.

### Spending limits

The tools refuse a call over these limits before they send anything, at
every approval level, `yolo` included. Change them under Integrations >
Runpod.

| Setting | Default | What it bounds |
| --- | --- | --- |
| `max_hourly_usd` | 1.00 | A new or started pod's price per hour (catalog price x GPU count). An unknown price is refused. |
| `max_gpu_count` | 1 | GPUs in one pod. |
| `max_running_pods` | 2 | Pods running at once, counting the one asked for. |
| `max_job_seconds` | 300 | A serverless job's execution timeout, sent with the job. |

`runpod_terminate_pod` also needs the pod id repeated in
`confirm_pod_id`. Stopping a pod is never limited: it ends GPU billing.

<a id="rendercom-and-vercel-hosting"></a>

## Render.com, Vercel and Heroku hosting

In **Integrations**, choose your provider. Sign in to the provider in your browser and paste only the API key or token into **Connect**. No provider CLI is needed, and Aura never needs your account password.

| Integration | Where to get the credential | Hub environment fallback |
|---|---|---|
| **Render Hosting** (`render-hosting`, not the `render-network` GPU service) | Create an API key in [Render account settings](https://dashboard.render.com/u/settings#api-keys). | `RENDER_API_KEY` |
| **Vercel** (`vercel`) | Create a token on the [Vercel tokens page](https://vercel.com/account/tokens) scoped to the intended team. Set **Team ID** (`team_id`) in Aura before connecting; tools cannot override it. | `VERCEL_TOKEN` |
| **Heroku** (`heroku`) | Reveal and copy the **API Key** in [Heroku account settings](https://dashboard.heroku.com/account). | `HEROKU_API_KEY` |

**Connect** tests the credential before storing it in the provider's vault slot. A stored credential takes precedence over the environment fallback. **Test** lists one page of targets: success confirms read access, not permission to deploy. All three integrations run on the hub; even when a cloud agent calls a tool, credentials stay off the worker.

Start with the narrowest provider account or team role that can read the intended targets and history. Grant deployment rights only if needed. Restrict **Access** before connecting: the default is all agents, and granting a provider grants all its tools, not just discovery or a particular environment. The registry rechecks caller access before dispatch. Reads and writes have different kernel mode and approval policies (see [Agent tools](#agent-tools)); the registry itself takes no mode or approval parameter, including for calls forwarded from cloud agents. Do not treat a target-name check or a `Write` label as deployment approval.

### Discover, inspect, then deploy

Use the IDs and exact names from discovery, not dashboard URLs. The examples show all required arguments. Only list tools accept an optional nonempty string `cursor`. No extra fields are accepted.

| Tool | Example JSON arguments |
|---|---|
| `render_hosting_list_targets` | `{}` |
| `render_hosting_list_deployments` | `{"target_id":"srv-app"}` |
| `render_hosting_deploy` | `{"target_id":"srv-app","target_name":"app","environment":"evm-stage","revision":"0123456789abcdef0123456789abcdef01234567"}` |
| `heroku_list_targets` | `{}` |
| `heroku_list_deployments` | `{"target_id":"12345678-1234-4567-89ab-0123456789ab"}` |
| `heroku_deploy` | `{"target_id":"12345678-1234-4567-89ab-0123456789ab","target_name":"app","source_url":"https://example.com/app.tar.gz","source_checksum":"SHA256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"}` |
| `vercel_list_targets` | `{}` |
| `vercel_list_deployments` | `{"target_id":"prj_app"}` |
| `vercel_deploy` | `{"target_id":"prj_app","target_name":"app","environment":"preview","deployment_id":"dpl_source"}` |

Lists return up to 20 `targets` or `deployments`. Pass `next_cursor` unchanged as `cursor` on the same list until it is null (on Render, the final request can return an empty page). Targets include `target_id` and `target_name`; Render also returns `environment`. For Render and Vercel, history and deploy results include `deployment_id`, `status` and `revision` (null if unavailable). A deploy result is not a promise that the build succeeded. If a deploy times out or its outcome is uncertain, **inspect deployment history before retrying**: the provider may already have accepted it.

- **Render:** `environment` must match the service's actual environment ID, not a name like `staging`. A service without an environment ID cannot deploy through this tool. Aura rechecks the service ID, name and environment before requesting the exact 40-hex-digit Git commit. Only Git-backed static sites and supported web services, private services and background workers can be pinned; no cron jobs, image-based services, branch names or implicit latest revision.
- **Vercel:** choose a source `deployment_id` from the project's history, not a Git SHA. Aura verifies the project ID, name and team, then checks that the source belongs to that project. Choose `preview` or `production` explicitly. A preview redeploy requires a verified preview source: Vercel must report `target` as `null` or `preview`, with no custom environment. A production source or missing target cannot be used for preview. This creates a new deployment; there is no upload, first deployment, custom environment or unscoped personal-account mode.
- **Heroku:** the target is the app, not an `environment`. Aura confirms the app UUID and exact name before submitting a build. Supply an HTTPS source archive URL without userinfo or a fragment, and the archive's actual checksum (`SHA256:` followed by 64 hexadecimal digits). `heroku_deploy` returns a `build_id` and `status`, not a release ID or confirmation that the app is live. `heroku_list_deployments` lists **releases**, not builds: each `deployment_id` is a release ID, alongside its `version` and `status`. A pending build may not have a release yet; check the build before resubmitting. See the [Heroku Platform API reference](https://devcenter.heroku.com/articles/platform-api-reference) for builds and releases.

## Render Network

Render Network ([rendernetwork.com](https://rendernetwork.com)) renders
Blender Cycles, Octane and Redshift jobs on rented GPUs, paid in prepaid
Render Credits (1 credit = 1 EUR). It isn't Render, the hosting service;
its id is `render-network`. These are phases R1, R2 and R4 of
[render-network-and-vault.md](render-network-and-vault.md): the tools
and transfers live in `aura-exec-tools/src/render_network`, the adapter
in `aura-engine-integrations/src/builtin/render_network.rs`.

### The token

In Render's web app (render.x.io), open Access Tokens and create a token
with the **Scenes, Jobs, Frames and Frame Outputs** permissions, not All.
Paste it under Integrations > Render Network > Connect. It is kept in
the vault as `integration.render-network`; without one there,
`RENDER_NETWORK_TOKEN` is read. It never goes to a cloud machine, and
aura never asks for the OTOY username and password. With neither, the
status says "Render API key not set", and every tool call and Test
fails at once with that message.

### Waiting on Render's API reference

Render's job API is approval-only and its reference isn't published (no
base URL, endpoints or response shapes). So every call goes through one
seam, `RenderApi`, and aura ships `UnpublishedApi`, which makes no call.
Until a client speaking Render's API replaces it:

- **Test and Connect check only the token's shape** (one word, no
  spaces), and say "not checked with Render". For this integration a
  passing Test doesn't yet prove the token works.
- **Agents get only `render_network_estimate`**, which works locally.
  The other tools, transfers included, are built and tested against a
  stand-in, but a tool is offered only when the backend can make every
  call it needs. Nothing billable can be submitted, and nothing is
  uploaded.
- Adding the token doesn't change this by itself: it reaches every
  call with no code change, but live calls need a client for Render's
  reference. The design doc lists what is untested against the live
  API.

To get the rest, request API access on render.x.io (Permissions >
Request API Access) and ask Render support for the reference.

### Tools

| Tool | What it does | Effect |
|---|---|---|
| `render_network_account` | Account, credit balance and this month's spend against its limit | read |
| `render_network_list_scenes` | Uploaded scenes with renderer, readiness and targets | read |
| `render_network_list_jobs` | Jobs with state, frames done and cost so far | read |
| `render_network_job_status` | One job, and whether aura created it | read |
| `render_network_estimate` | A job's cost: Render's estimate, else OB score × hours per frame × frames × the tier's rate | read |
| `render_network_transfer_status` | This agent's uploads and downloads: bytes and parts done, how each ended | read |
| `render_network_upload_scene` | Check a `.zip` or `.orbx` in the workspace and upload it in the background; returns a transfer id | changes |
| `render_network_download_outputs` | Download a job's approved frames into `renders/<job id>/` in the background; skips frames already there | changes |
| `render_network_cancel_job` | Cancel a job; rendered frames are still billed. Never limited | changes |
| `render_network_create_job` | Submit a job on an uploaded scene | spends money |
| `render_network_approve_frames` | Approve frames of a job aura created | spends money |

### Spending limits

Checked inside the tools before anything that spends is sent, at every
approval level, `yolo` included. An unknown estimate or balance is
refused. Set them under Integrations > Render Network > Settings:

| Setting | Default | Bounds |
|---|---|---|
| `max_credits_per_job` | 25 | A job's estimate |
| `max_credits_per_month` | 100 | This calendar month's jobs, from the spend ledger, plus this one |
| `max_frames_per_job` | 250 | Frames in one job |
| `allowed_tiers` | `economy` | Tiers a job may use |
| `max_gpus` | 2 | GPUs per node (also within the tier's own range) |
| `max_vram_gb` | 11 | The minimum VRAM a job asks for (one of the tier's choices) |
| `auto_approve` | false | Whether a job may approve its frames without review |
| `ob_score` | none | Your OctaneBench score, for local estimates |
| `economy_credits_per_obh`, `priority_credits_per_obh` | none | Each tier's rate as its card in the web app shows it; Render publishes no rates |
| `max_upload_gb` | 10 | One uploaded archive (Render allows 100) |
| `max_download_gb` | 20 | What one download writes |

Every job aura creates is a row in the spend ledger,
`render-network-ledger.json` in the integrations folder: job, agent,
estimate, reported cost and month. One lock covers the checks and the
submit, so two agents can't both pass the month's limit. A ledger that
can't be read refuses spending rather than forgetting the month. A job
aura created whose reported cost passes 1.5 × `max_credits_per_job` is
cancelled when a tool next reads it; jobs from the web app are never
cancelled.

### Transfers

An upload or download can't fit a tool call's time, so the tool checks
its arguments, starts the transfer in the background and returns its
id. Follow it with `render_network_transfer_status`; when it ends the
agent gets a line in its chat and a prompt. Transfers read and write
only in the calling agent's workspace: an upload's path must resolve
inside it (symlinks included), and frames go to `renders/<job id>/`.
A Cycles ZIP must hold its `.blend` at the top level, Redshift a
`.c4d` and an Octane ZIP an `.orbx`. A download needs its size plus
10% free on disk before it starts. At most 2 transfers run per agent
and 4 in all. Uploads go in parts of at most 64 MiB, each tried again
on server and network errors (3 retries); a download writes
`<file>.part` and renames it when complete, and fails after 5 minutes
without bytes. Transfers are kept in memory: after a restart, run a
download again and it skips frames already there.

Cloud agents get the same tools (phase R4). Spending and reads run on
the hub with its token and limits; uploads and downloads run on the
machine, which asks the hub only for presigned URLs, so no token
reaches it. On a machine there is no message when a transfer ends:
the agent polls `render_network_transfer_status`.

### Skills and assisted mode

The `render` agent picks Render Network for final Cycles, Octane and
Redshift frames and RunPod for the rest (`definitions/render.md`). Its
`batch-renders` skill packs the scene, test-renders a frame from the
package, runs `render_network_estimate` and says the estimate before
anything is submitted; `blender-render-settings` says how to set a file
up for it.

While only the estimate tool is offered, the agent works in **assisted
mode**: it stops after the estimate and writes
`renders/RENDER-NETWORK.md` in its workspace, naming the file to upload,
the job settings and the expected cost. You upload and submit in
Render's web app or the Manager, then drop the frames into the
workspace.

## Later

These are not done yet:

- **`aura cloud setup` still mints into `~/.aura/.env`.** That key is
  global, while the panel's store belongs to one data directory, so a
  key minted by setup stays in `.env`. Setup now says so and stops when
  the panel already holds a key. Minting straight into the sealed store
  needs the store to be global first.
- **aura-os trusted integrations** (`resolver/trusted`) and **plugin
  connectors** should be listed through the same registry.
- **Access changed mid-session.** An agent whose kernel was built before
  its access allowed an integration gets the tools with its next kernel.
- **`aura -p`, `task` subagents and compare runs.** `aura -p` doesn't
  open the integrations, and `task` subagent turns and compare attempts
  don't append their tools to the model's list yet; agents' own turns do.
- **Channel access in the app.** Kernels pass no channel id yet, so
  `Access::Only { channels }` only applies where a caller passes one.
- **OAuth sign-in flows** (`AuthKind::OAuth` is declared only), and
  **GitHub agent tools** (pull requests, issues).
- **Render Network's API client** is designed in
  [render-network-and-vault.md](render-network-and-vault.md); its
  transfers (R2), its cloud agents (R4), integration tools for cloud
  agents through the hub (C2) and the secrets vault are built. The
  client waits on Render's API reference.
