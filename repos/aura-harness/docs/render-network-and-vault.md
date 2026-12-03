# Render Network and a secrets vault

Status: **R1, R2, R3, R4, V1, V2, V3, V4, C1 and C2 built; the rest is design.**

- **R1** is built behind a seam that makes no Render call: the token,
  the manifest, the tools, the limits, the ledger and the watchdog,
  tested against a fake backend. The user now has a Render token, but
  Render still publishes no API reference (base URL, endpoints, shapes),
  so the shipped backend stays `UnpublishedApi` until Phase 0's answer
  arrives (see `docs/integrations.md`, "Render Network"). That answer is
  the one blocker on every live Render call: R1's, and R2's and R4's
  transfers. A key alone doesn't unblock them: once it is in the vault
  it reaches every call with no code change, but the calls still go to
  `UnpublishedApi` until a client for the published reference plugs in
  (section 3, "What is untested against Render's live API").
- **R2** is built behind the same seam: chunked uploads, downloads into
  `renders/<job>/`, the size, disk and path checks, background transfers
  with `transfer_status` and an inbox line, and the workspace root in
  `IntegrationContext`, tested against a stand-in (the fake, an
  in-memory byte store and a loopback HTTP server). See section 3,
  "Timeouts and sizes", "As built (R2)".
- **R4** is built: cloud agents get Render Network's tools, the
  spending ones run on the hub (C2) and the transfers on the machine
  with presigned URLs the hub asks for. See section 3, "Cloud agents",
  "As built (R4)".
- **V1** is built: `crates/store/aura-store-vault` and the `vault` and
  `vault_audit` families, not yet wired into the app (V2 does that).
- **V2** is built, `AuthKind::Login` and Connect's two prompts
  included (they came after V4; no built-in integration uses them yet,
  since Render signs in with a token, decision 2). Credentials live in
  the vault, `secrets.sealed` is moved in on first start, and an agent's
  call reads through the entry's policy. The `UseContext` of the user's
  own Test or Connect carries no agent, so only the policy's
  integrations are checked for it.
- **V4** is built: the VAULT screen is a mode of the Integrations app,
  opened by "Vault ›", pinned under the integrations (see "Where users
  enter credentials" for why it isn't a header button). The desktop
  draws the same screen.
- **C1** is built: host-bound entries reach cloud machines as boxd
  secrets (`aura-engine-cloud`'s `vault_sync`), as "Cloud machines: how
  a VM gets a secret" describes; its "As built" notes say what differs.
- **C2** is built, in two parts: the frames, `NODE_PROTOCOL` 2 and the
  node's side, then the hub running the calls. Cloud agents get
  Runpod's tools, run on the hub, and since R4 Render Network's. See
  section 3, "Cloud agents", "As built", and the decisions listed
  there.
- **V3** is built: the shadow domains `vault` (codes 28-29) and `spend`
  (code 30, the Render ledger), in `docs/postgres-stores.md`. It went
  before V2: the two are independent once V1 is in.
- The open questions of section 7 were answered with their
  recommendations on 2 December 2026, so the remaining phases go ahead
  in section 5's order. Each answer is marked **Chosen** there and can
  be changed.

This doc covers two linked features:

1. A **Render Network integration**
   ([rendernetwork.com](https://rendernetwork.com)). The user, local agents
   and agents on cloud machines would submit and manage GPU render jobs
   (Blender Cycles, Octane, Redshift) through agent tools.
2. A **secrets vault** for the passwords, API keys and tokens that
   integrations such as Render Network sign in with. It is kept in the
   local store and copied to the Postgres shadow copy.

Render Network is not Render, the hosting service: `Dockerfile.render`
and the "hosted (Render) setup" in `running.md` deploy aura to render.com
and have nothing to do with this. To keep the two apart, the integration's
id is `render-network`.

Render's docs were read on 2 December 2026: the GitBook at
[know.rendernetwork.com](https://know.rendernetwork.com) (including its
[`llms.txt`](https://know.rendernetwork.com/llms.txt) index and its
question endpoint), and the Render Network Manager app's public help
([nordskill/render-network-manager-app](https://github.com/nordskill/render-network-manager-app)).
The repo was read at `5403a56f`.

## 1. What Render Network offers today

### What it renders

| Renderer | What is uploaded | From |
|---|---|---|
| Blender **Cycles** | A ZIP of the packed `.blend` and its assets (caches and image sequences included) | Blender |
| **Octane** | An ORBX package, or a ZIP holding one | Octane Standalone, Blender, Houdini/Solaris, Unreal, Cinema 4D |
| **Redshift** | A ZIP of the collected Cinema 4D project | Cinema 4D only |

Uploads are `.zip` or `.orbx`, at most **100 GB** each, and an upload
needs a balance of at least **5 credits**
([supported software](https://know.rendernetwork.com/docs/get-started/supported-software.md),
[Blender with Cycles](https://know.rendernetwork.com/docs/prepare-your-scene/blender-cycles.md)).
It also offers generative AI tools from partners (Runway, Black Forest
Labs, Luma, Stability), which this design leaves out.

It does **not** render EEVEE, Unreal's own Lumen or Movie Render Queue,
Arnold or V-Ray. Unreal scenes reach it only through Octane for Unreal.
For those engines, the Runpod integration (`docs/integrations.md`,
"Runpod") stays the way to rent a GPU.

### The API: it exists, but access is gated and it isn't documented

- Render's [API access](https://know.rendernetwork.com/docs/tools-and-api/api-access.md)
  page says custom tools can "upload scenes, create jobs, follow
  rendering progress, and download outputs".
- Access has to be **requested**. The account's Permissions tab has a
  "Request API Access" button; Render then whitelists the account
  ([API access guide](https://know.rendernetwork.com/getting-started/using-the-render-network-manager-app-and-render-network-api/render-network-api-access.md)).
  For a custom tool, the docs say to contact support and say what is
  being automated.
- **No reference is published:** no base URL, endpoints, request or
  response shapes, rate limits or error codes. Render's own docs-answer
  endpoint confirms it: "The documentation … does not publish a REST API
  reference". The web app talks to `render-api.x.io`, which is private.
- **No cost or estimate endpoint is documented.** Estimates are a web-app
  feature.
- **There is no SDK, no CLI and no MCP server for jobs.** The only MCP
  is GitBook's docs-search server (`know.rendernetwork.com/~gitbook/mcp`).
  It can read Render's documentation, but it cannot upload, submit or
  download anything.
- The **Render Network Manager** desktop app (Windows, macOS, Linux
  AppImage; no source is published) has a "local API". The Cinema 4D
  Wizard submits jobs through it. That API is not documented either.

### Sign-in

- **Access tokens**
  ([docs](https://know.rendernetwork.com/docs/web-app/access-keys.md)):
  - They are created in the web app under Access Tokens, with scopes
    such as Scenes, Jobs, Frames and Frame Outputs, or All.
  - They can be renamed, re-scoped, revoked or deleted, and can be
    copied again later.
  - "Last Used" always reads "Not available", so Render can't say which
    tool still uses a token.
- The Manager also signs in with an **OTOY username and password**.
  That password opens the whole account, billing included.
- There is **no OAuth**.

### Billing

- Jobs are paid in **Render Credits**, prepaid with Stripe or PayPal.
  **One credit is €1**, the smallest purchase is one credit, and credits
  can't be withdrawn
  ([Buy Render Credits](https://know.rendernetwork.com/docs/web-app/render-credits.md)).
- The RENDER token (SPL, on Solana) is burned to issue credits. The
  current app does not pay for a job from a wallet, so **no wallet is
  involved** in a job.
- **Tiers**
  ([render tiers](https://know.rendernetwork.com/docs/web-app/render-tiers.md)):

  | Tier | GPUs per node | Minimum VRAM choices | How it is chosen |
  |---|---|---|---|
  | Economy | 1-4 | 3, 6, 8 or 11 GB | Selected in the job form |
  | Priority | 1-8 (Redshift 1-4) | 3 to 32 GB | Selected in the job form |
  | Trusted Partners | by contract | by contract | "Contact Us" |

  Each tier card shows its credit rate. The docs give no table of rates.
- **Estimates** are OctaneBench score × time per frame × frames × the
  tier's rate
  ([cost calculator](https://know.rendernetwork.com/docs/web-app/cost-calculator.md)).
  They are not quotes: the final price follows the actual render time.
- Render work that has finished is billed **even when the job is
  cancelled**.
- **Frame approval:** with Auto Approve off, finished frames wait for
  review and can't be downloaded until approved. The legacy docs say
  credits are charged at approval and that frames are approved
  automatically 72 hours after the job ends. The current docs don't say
  when credits are charged. Auto-download requires Auto Approve.

### A job, start to end

```mermaid
flowchart LR
    P[Package scene<br/>ZIP / ORBX] --> U[Upload] --> R[Processing<br/>then Ready]
    R --> J[Create job<br/>target, frames, resolution,<br/>passes, tier, VRAM, GPUs]
    J --> X[Rendering]
    X --> A{Auto Approve?}
    A -- off --> V[Review, approve frames]
    A -- on --> D
    V --> D[Download<br/>links expire]
```

- A scene can be uploaded once and used by many jobs.
- Differential uploads reuse assets that are already uploaded.
- Download links expire, and an expired job no longer offers downloads.
  The docs give no fixed expiry time.

### What is not possible today

The user should know these limits before deciding:

- **No self-serve job API.** No agent can submit a job until Render
  grants API access to the account and hands over the endpoint
  reference (Phase 0). Everything in section 3 that calls Render waits
  on that.
- **No job MCP to wrap.** The integration has to be native.
- **Agents can't buy credits.** Buying is a Stripe or PayPal checkout in
  the browser. No wallet pays for jobs, so there is no wallet for an
  agent to hold. This design wants it that way: the prepaid balance is
  the hard ceiling on spend.
- **No cost figure from Render before a job runs**, unless the API
  offers one that isn't documented. Until then, estimates are computed
  locally from the formula above and are only estimates.
- **No completion-time guarantee.** Tiers advertise capacity, not
  deadlines.
- **No EEVEE, Lumen, Arnold or V-Ray.**

## 2. What aura keeps secrets in today

Aura already keeps secrets in three places, and none of them fits the
whole job:

| Store | Where | Holds | Encryption | Postgres | Gaps for this work |
|---|---|---|---|---|---|
| Integration secrets: `SealedSecrets` (`aura-engine-integrations/src/secret.rs`) | Hub: `D/integrations/secrets.sealed`, one file | One string per integration id (Runpod's key, boxd's, GitHub's token) | The whole file in #93's AES-256-GCM `SealCipher` envelope, using the local store key (OS keychain `aura/store-key:<uuid>`, else `AURA_STATE_KEY_FILE`); `0600`; atomic replace | Copied as **one opaque row**, `integration_secrets` (code 17), never opened (`aura-store-shadow/src/domains/stores/integrations.rs`) | One string only, so no username/password and no expiry. No metadata, audit, rotation record or per-secret access (access is per integration, `Access`). Every write rewrites the whole file |
| TEE vault: `SecretsVault` (`aura-store-db/src/vault.rs`) | Cloud node: the `secrets` column family | Named values, up to 8 KiB, with a description | Sealed under the TEE-released key in sealed mode; **plain JSON in dev mode** | Planned as table `secrets` (`postgres-migration.md` §2.2); no code | Node-only. Read over `GET /secrets/:name?reveal=true` by anything holding the gateway's bearer token. No access rules or audit |
| Sign-in vault (`aura-auth`) | `H/auth/`, OS keychain or sealed files | Plan and zOS sign-in tokens | Keychain, or `SealCipher` files | Never (D9) | Out of scope: sign-in tokens stay where they are |

Some things around the stores matter here too:

- **Delivery to cloud machines exists only for aura's own tokens.**
  - Plan tokens (`aura-engine-cloud/src/plans.rs`, `PlanSync`) and
    GitHub App repository tokens (`repos.rs`) reach machines as **boxd
    host-bound secrets** (`VmProvider::set_secret`,
    `HostSecret { name, value, domains, replace_in }`). The machine
    holds only a `bxds_` placeholder, and boxd's egress proxy swaps in
    the real value on requests to the bound hosts.
  - The integration manifest declares
    `CloudDelivery::HostBound { env }`, but **nothing reads it yet**:
    every integration is effectively `Never`.
- **Cloud agents got no integration tools at all.** `aura-node` doesn't
  use `aura-engine-integrations`; only `aura-app` (the hub) registers
  them. Runpod was local-only for the same reason. (C2 changed this:
  their calls now run on the hub.)
- **Runpod is the pattern to follow**
  (`aura-exec-tools/src/runpod`, adapter
  `aura-engine-integrations/src/builtin/runpod.rs`):
  - The key is read on every call, used only in the `Authorization`
    header, and redacted in `Debug` and `Display`.
  - Spend limits are checked before any request that spends, at every
    approval level including `yolo`.
  - Each tool has its own timeout (45 s by default, 90 s for a job that
    waits, 30 s for logs), and results are capped at 32 KiB.
  - Tool effects (`Read`, `Write`, `Spends`, `Destroys`) drive the mode
    gate and the approval prompts.
- **Where users enter credentials today:** the INTEGRATIONS panel (the
  plug icon in the agents panel's header, in the terminal and the
  desktop). A row's menu offers Connect… (a masked key in the input,
  Ctrl+V to paste), Settings, Test and Disconnect. Connect runs the
  health check with the new key and stores it only when the check
  passes.

So the integration model already gives Render Network a place to keep a
token, a panel and the agent tools, and that is enough for the job tools
(Phase R1). It doesn't give username/password entries, per-secret access
rules, an audit trail, rotation, or a way for a credential to reach a
cloud machine. Section 4 adds those.

## 3. The Render Network integration

### Native, not a wrapped MCP

There is no job MCP to wrap: Render's only MCP searches its docs. The
integration is native, built the way Runpod's is:

- The tools go in `aura-exec-tools/src/render_network/`: client, error,
  limits, transfers and tools, each its own module, each file under 500
  lines.
- The adapter goes in
  `aura-engine-integrations/src/builtin/render_network.rs` and registers
  next to Runpod in `builtin/mod.rs`.
- Agents see each tool as `render_network_<tool>`.

A native tool also keeps what an MCP server would take away: the spend
limits checked before anything is sent, the tool effects that drive
approval, timeouts set per tool, and a token that never leaves the
process.

The docs MCP can be added later as a read-only extra, so the render
agent can look things up in Render's docs. That isn't needed: the agent
can already read the `.md` pages with its web tools.

**What this design will not do.** It will not build on the private
`render-api.x.io` as the web app uses it, or on the Manager app's
undocumented local API. Both could change without notice, and using
them without Render's agreement may breach its terms. If Phase 0 is
refused, see "Without API access" below.

### Sign-in: a scoped token, never the password

- The manifest says `AuthKind::ApiKey`, labelled **Access token**, with
  the hint "create one at render.x.io > Access Tokens; needs API access"
  and the env variable `RENDER_NETWORK_TOKEN`.
- The user creates a token with **Scenes, Jobs, Frames and Frame
  Outputs** only, never All, and pastes it under **Integrations > Render
  Network > Connect…**.
- **Test** is one read call (the account or balance endpoint, whichever
  Phase 0's reference names). It reports the account and the balance,
  with the email masked as Runpod masks it.
- **The OTOY password is never stored.** It opens billing and every
  token, it can't be scoped, and Render's own docs prefer tokens for
  tools. The vault (section 4) can hold usernames and passwords for
  services that offer nothing else; Render isn't one of them.

### Tools

The names and arguments below are the target. Phase R1 maps them onto
the endpoints Render's reference names, and drops any tool it can't back.

| Tool | What it does | Effect |
|---|---|---|
| `account` | Account id, credit balance, the tiers this account may use | Read |
| `list_scenes` | Uploaded scenes: id, name, renderer, state, size | Read |
| `list_jobs` | Recent jobs: id, scene, state, frames done/total, cost so far | Read |
| `job_status` | One job: state per frame, errors, cost, download availability | Read |
| `estimate` | Credits for a job: Render's estimate if the API has one, else computed locally from OB score × seconds per frame × frames × the tier's rate | Read |
| `transfer_status` | Progress of an upload or download this agent started | Read |
| `upload_scene` | Upload a ZIP/ORBX from the agent's workspace; starts a transfer, returns its id | Write |
| `download_outputs` | Download a job's approved frames into the workspace; starts a transfer | Write |
| `cancel_job` | Cancel a job. Never limited, since it stops spending (like Runpod's stop) | Write |
| `create_job` | Create and start a job on a Ready scene | Spends |
| `approve_frames` | Approve frames: all done, or a list | Spends |

How a tool's effect decides when it runs (`docs/integrations.md`,
"Agent tools"):

- Read tools run in plan and ask mode, and never ask before running.
- Write and Spends tools run in agent mode only, and ask first under
  `ask` and `strict`.
- No tool deletes a scene: Render's retention covers that. If one is
  added later, it is `Destroys` and needs the scene id typed again, like
  `runpod_terminate_pod`.

### Cost control

Spend has four guards. Each would bound the spend on its own:

1. **The prepaid balance.** Credits are bought by hand in the browser,
   and no tool buys them. Agents can't spend more than the user has
   already paid for.
2. **Limits checked before sending, at every approval level, `yolo`
   included.** They are integration settings, edited under Integrations
   > Render Network > Settings:

   | Setting | Default | What it bounds |
   |---|---|---|
   | `max_credits_per_job` | 25 | A job's estimate (credits = €) |
   | `max_credits_per_month` | 100 | Estimates of jobs created this calendar month, plus this job's, from the local spend ledger |
   | `max_frames_per_job` | 250 | Frames in one job |
   | `allowed_tiers` | `economy` | Tiers a job may use (`economy`, `priority`) |
   | `max_gpus` | 2 | GPUs per node |
   | `max_vram_gb` | 11 | Minimum VRAM a job may ask for |
   | `ob_score` | none | The OctaneBench score of the machine that timed a test frame, for local estimates |
   | `auto_approve` | off | Whether new jobs approve their frames themselves |

   - `create_job` needs `seconds_per_frame`, measured on a local test
     render. Without it, or without a rate for the tier, the estimate is
     unknown, and **an unknown estimate is refused** (Runpod refuses an
     unknown price the same way).
   - `create_job` is also refused when the estimate is over the balance.
3. **Approval prompts.** `create_job` and `approve_frames` are `Spends`,
   so under `ask` and `strict` the user sees the estimate in the prompt.
   With `auto_approve` off, frames can't be downloaded until
   `approve_frames` runs. If approval is what charges (the legacy docs
   say so), that is a second place the user can stop spend.
4. **The spend ledger.**
   - It is a small file kept by the integrations service, holding one
     row per job: job id, agent, estimate, reported cost and month.
   - When the API reports a job's cost, `job_status` stores it in the
     ledger.
   - The month's limit uses the larger of the estimate and the reported
     cost for each job.
   - A job whose reported cost passes 1.5 × `max_credits_per_job` is
     cancelled by the service, and the agent and the user are told.

The `render` agent definition and its `batch-renders` skill gain the
same rule they already have for Runpod (Phase R3). The agent renders a
test frame locally or at low quality first, says the estimate before a
full job, and stops at the limits.

### Timeouts and sizes

**Control calls** (all but the two transfer tools) time out at 30 s
(`ToolSpec::timeout`), and their results are capped at 32 KiB, as
Runpod's are.

A **transfer** can't fit a tool call's time limit: a 10 GB upload takes
minutes. `upload_scene` and `download_outputs` therefore only check
their arguments, start the transfer in the background in the
integrations service, and return a transfer id. The agent follows the
transfer with `transfer_status`, and the service posts a line to the
agent's inbox when the transfer ends.

| Limit | Default | Why |
|---|---|---|
| `max_upload_gb` (setting) | 10 | Render allows 100 GB. A larger scene is usually a packing mistake, and the user can raise the limit |
| `max_download_gb` (setting) | 20 | A long EXR sequence with passes is large; this keeps one job from filling the disk |
| Free disk before a download | estimated size + 10% | Refused before it starts, not halfway |
| Upload chunk | 64 MiB, 120 s per chunk, 3 retries with backoff | Render's Manager chunks too; a lost chunk costs one chunk |
| Download | 300 s per file, written to `<file>.part` and renamed | A cut download never looks like a frame |
| Stall | 5 min without progress fails the transfer | |
| Transfers at once | 2 per agent, 4 per hub | Keeps the hub's link and disk usable |

**Paths:**
- A path must stay inside the calling agent's workspace. It is
  normalized, symlinks are resolved, and the result is checked under the
  root, as the file tools check paths.
- Downloads go to `renders/<job id>/` in the workspace, and frames that
  are already there are skipped. That doubles as a resume after a
  failed download.
- Before uploading, `upload_scene` checks the archive: a Cycles ZIP must
  hold a `.blend` at its top level, and an ORBX must be readable.

Today a tool call knows its caller's agent id and channel. For the path
checks, the integration's context has to learn the caller's **workspace
root** too. That is a small, shared change to `IntegrationContext`,
made in Phase R2.

**As built (R2).** In `aura-exec-tools`'s `render_network/transfer/`
(plan, limits, paths, archive, mover, disk, run and the table) and
`render_network/tools/transfer.rs`:

- **The seam grew three calls:** `start_upload(UploadRequest)` answers
  an `UploadPlan` (an upload id and presigned parts: number, URL,
  offset, length), `finish_upload(upload id, part receipts)` answers
  the scene, and `job_outputs(job)` answers the job's files (name,
  size if known, presigned URL, frame, approved). `UnpublishedApi`
  makes none of them, so with it no transfer tool is offered, as R1
  does for its tools; `transfer_status` is offered with either
  transfer tool.
- **Plans are checked, never guessed around:** parts numbered from 1,
  contiguous, covering the file, 1 byte to 64 MiB each, at most 1,600;
  output names one plain path component, each listed once; URLs
  `https` only (and the loopback and `mem://` stand-ins tests use). A
  plan that breaks a rule is `BadResponse`, and no byte is sent.
  Presigned URLs count as credentials: never shown to the model,
  logged, printed by `Debug` or put in an error.
- **Upload** checks the path inside the workspace (`Sandbox`:
  normalized, symlinks resolved), then the archive: its ZIP central
  directory is read here, ZIP64 included and bounded to 64 MiB, with no
  `zip` dependency. A Cycles ZIP needs a top-level `.blend`, Redshift a
  `.c4d`, an Octane ZIP an `.orbx`; the renderer is inferred when not
  given. The size is held to `max_upload_gb` (10) and Render's 100 GB.
  Parts are sent in order, each tried again on 5xx, network errors and
  timeouts (3 retries, 1, 2 and 4 s), never on a 4xx; a 401 or 403 says
  the link expired. A part without an ETag fails the transfer.
- **Download** takes only approved files (it says how many wait for
  approval), skips files already in `renders/<job>/` at the size Render
  gives, refuses a total over `max_download_gb` (20) or over the free
  disk less 10% before it starts, and stops at the limit even when sizes
  weren't known. Each file goes to `<file>.part`, renamed when complete,
  within 300 s and with a stall timer (5 min without bytes); a cut file
  never looks like a frame. The `renders` folder is checked inside the
  workspace before anything is made in it.
- **The table** (`Transfers`) is in memory, at most 2 transfers per
  agent and 4 in all, checked before Render is asked. A transfer whose
  task stops without saying how it ended is marked failed. The app keeps
  one table and tells the agent when a transfer ends: a chat line and a
  prompt, topic `render-transfer:<id>` (`aura-app`'s
  `integrations/transfers.rs`).
- **The workspace:** `IntegrationContext::with_workspace` and
  `Registry::call_at`; an agent's integration tool passes its sandbox
  root. A call without a workspace may not transfer.
- **No key:** the status says "Render API key not set", and every tool
  call and Test fails at once with it (`NotConnected`), never waiting on
  Render.
- **Decisions (R2), each changeable:**
  - *No guessed client.* Decision 1 stands: the transfers are built and
    tested behind the seam, against the design's shapes, not Render's
    unpublished ones.
  - *Presigned URLs,* as section 3's cloud design prefers; a transfer
    that needs the token instead is the host-bound fallback, not built.
  - *In memory.* A restart forgets transfers; a download run again
    resumes by skipping frames already there. No cancel-transfer tool.
  - *Unknown free space passes:* when the disk can't be read, the
    download's byte cap still bounds it.
  - *Errors:* a refused transfer (size, disk, transfers at once) is
    `RenderError::TransferLimit`, reported as `Refused`.

#### What is untested against Render's live API

Everything Render-facing in R1 and R2 is tested only against the
stand-in. None of the following has been checked against Render,
because its reference isn't published and no backend speaks it:

- the base URL, endpoints, request and response shapes, status codes
  and rate limits of every call (account, scenes, jobs, estimate,
  create, approve, cancel, start and finish upload, job outputs);
- that uploads use presigned part URLs, the part size (64 MiB is the
  design's), that a part's receipt is its ETag, and how an upload is
  finished;
- that outputs come with presigned download URLs and sizes, and how
  long the links last;
- which token scopes each call needs, and whether a 401 or 403 from a
  store means an expired link;
- the job states Render reports and how they map onto `JobState`;
- the cost fields the watchdog reads, and when credits are charged;
- for cloud agents (R4), that presigned URLs work from a cloud machine
  without the token, and that they last long enough for the machine to
  page through a download plan before fetching.

What is tested: the tools, limits, ledger, watchdog, plans' checks,
archive checks, paths, retries, stalls, the byte and disk caps, the
table, the inbox line, and that no error or result carries the token,
against `FakeRender`, `MemoryMover` and a loopback HTTP server
(`HttpMover`'s own requests). When Render's reference arrives, the
work is one `RenderApi` implementation (and a test against a recorded
exchange), then Connect and Test with the key.

**Packing a scene is the agent's job, with a skill, not a tool.** The
`render` agent runs Blender headless to pack resources
(`bpy.ops.file.pack_all()`, external caches and sequences beside it),
zips the result, and test-renders a frame from the ZIP's contents
locally. Phase R3 writes that as a skill.

### How agents find the tools

Discovery works as it does for Runpod:

- Once Render Network is connected, its tools are added to each turn's
  tool list for every agent whose `Access` allows them (by default every
  agent; the panel's Access setting narrows it).
- The `render` permanent agent's definition (`render.md`) names Render
  Network for final Cycles, Octane and Redshift renders, and Runpod for
  EEVEE, Unreal and anything custom.
- Its skills (`batch-renders`, `blender-render-settings`) say how to
  pack, test, estimate, submit, approve and download.

### Cloud agents

Cloud agents got no integration tools before C2 (section 2). Render
for them needs two shared pieces, each of which helps every
integration, Runpod included:

- **C2, tools run on the hub.**
  - The hub puts the integration tools an agent may use into its run
    request.
  - The node offers them to the model, and runs each call by sending a
    new mesh frame (`IntegrationCall { call_id, agent, tool, args }`,
    answered by `IntegrationResult`) to the hub.
  - The hub checks access and limits and calls the service with the
    token it holds.
  - So the **limits, the ledger and the account token never leave the
    hub**.
  - This raises `NODE_PROTOCOL`.
  - **As built (C2 part 1, protocol and node):** the frames are
    `MeshFrame::IntegrationCall` and `IntegrationResult`
    (`aura-core-protocol`'s `cloud/integration.rs`), and the run
    request carries the tools as `AgentCapabilities::hub_tools`
    (`HubTool { name, description, input_schema, read_only,
    timeout_ms }`, no TypeScript binding: aura-os never sends it).
    `MESH_PROTOCOL` and `NODE_PROTOCOL` are 2. A cloud node registers
    one tool per entry for the session's own agent (`aura-node`'s
    `hub_tools`) and sends each call up its hub socket. A call fails,
    and is never sent again, when no hub socket has said hello within
    10 s ("no link to the app"), when the hub's hello says mesh
    protocol 1 ("the app is older than this machine's aura"), when the
    socket closes before the answer, or after the tool's time plus
    15 s. Arguments over 64 KiB are refused before sending.
  - **As built (C2 part 2, the hub):** the app hands the cloud hub its
    integrations (`HubIntegrations`, `aura-app`'s
    `integrations/cloud_tools.rs`), next to C1's vault deliveries.
    Each turn lists the tools of the connected integrations whose
    manifest says `CloudTools::OnHub` and whose Access allows the
    agent, less the tools its permanent agent turns off
    (`CloudHub::integration_tools`). The link's `IntegrationCall`
    runs through `Registry::call_from_cloud`, which checks Access and
    connection again and reads the credential as
    `Reader::CloudAgent`; the integration's own limits apply as for a
    local agent. The hub answers on the same link
    (`hub/integration_calls.rs`).
  - **Decisions (C2), each changeable:**
    - *Opt-in per integration.* `Manifest::cloud_tools` decides.
      Runpod is `OnHub`, and Render Network since R4 (decision 4);
      GitHub and boxd have no tools.
    - *Versions fail loudly.* A new hub with an old node updates the
      node before the turn, or fails it with `OutdatedNode`, as earlier
      bumps do. An old hub lists no hub tools, and a call made anyway
      fails at once, since its hello says mesh protocol 1. With the
      app closed a call fails after 10 s: "no link to the app".
    - *Who.* Only the placed agent's own turns get hub tools, with no
      channel, as local agents' calls have today, and only for an
      agent placed by the user signed in here (or this computer's
      local profile), whose keys the hub holds. Agents it spawns on
      the machine get none: the hub runs calls only for the link's own
      agent.
    - *No approval prompts.* Hub tools run without them, like every
      tool on a cloud machine (`cloud_policy`). The integration's
      limits, checked on the hub at every level, are the guard, and
      Access narrows who gets them. Read tools are classed `Invoke`,
      the rest `Network`, for the node's mode gate.
    - *Dropped links.* A call cut off by a dropped socket fails and is
      never sent again: it may already have spent.
    - *Audit.* Every call that reads a vault credential is a `use`
      row whose principal says it came from the cloud machine
      (`Principal::Integration { cloud: true }`, merged apart from
      local uses). Every refusal is a `deny` row: the integration's
      Access (`agent`, now audited for local agents too), not offered
      to cloud agents (`not_for_cloud`), or the entry's policy. A key
      from the hub's environment has no entry to audit, so the hub's
      `tracing` line (agent, tool, outcome, time; never arguments or
      results) is its only record.
    - *Limits.* Arguments up to 64 KiB, results up to 256 KiB (a
      larger one is answered as an error asking for less), at most 8
      calls per agent at once.
- **C1, host-bound delivery.**
  - Transfers move bytes that live on the machine. Routing gigabytes
    through the hub would be slow, so the machine moves them itself.
  - If Render's upload and download go to **presigned URLs**, the hub
    asks Render for the URLs and hands them over, and **no token
    reaches the machine at all**.
  - If they need the token, the machine gets a **second, narrower
    token** (Scenes and Frame Outputs only, without Jobs). It is
    delivered as a boxd host-bound secret, bound to Render's upload and
    download hosts and replaced in headers only. The machine holds only
    the placeholder.

```mermaid
sequenceDiagram
    participant A as Agent on VM
    participant N as Node
    participant H as Hub (limits, ledger, token)
    participant R as Render Network
    A->>N: render_network_upload_scene(path)
    N->>R: chunks (presigned URL, or host-bound placeholder)
    A->>N: render_network_create_job(scene, frames, tier)
    N->>H: IntegrationCall (mesh)
    H->>H: access + limits + ledger
    H->>R: create job (account token)
    R-->>H: job id
    H-->>N: IntegrationResult
    A->>N: render_network_download_outputs(job)
    N->>R: frames into workspace
```

**As built (R4).** Render Network's manifest says
`CloudTools::OnHub`, so cloud agents get its tools through C2, with
Access, the limits, the ledger and the token on the hub.

- **Transfers run on the machine.** A `ToolSpec` can say `on_node`
  (`Upload`, `Download`, `Status`), carried to the node as
  `HubTool::node_transfer` (serde default, so an older node ignores
  it). The node registers `NodeTransferTool` for such a tool
  (`aura-node`'s `hub_tools/transfer.rs`), which runs
  `aura-exec-tools`'s `render_network::node`:
  - *upload* checks the path and the archive in the machine's
    workspace, asks the hub for the plan (`{"node": {"step": "plan",
    "request"}}`; the hub checks `max_upload_gb` and Render's plan),
    sends the parts to the presigned URLs, then asks the hub to finish
    with the receipts (`"step": "finish"`);
  - *download* asks the hub for the approved files in pages of 200
    (`"step": "plan", "offset"`), with the hub's download limit, checks
    the machine's disk, and writes `renders/<job>/` on the machine;
  - *status* reads the machine's own transfers table, kept on
    `HubCalls`.
- **No token reaches the machine:** the hub answers presigned URLs
  only. The machine's paths never go to the hub.
- **Decisions (R4), each changeable:**
  - *Presigned URLs; the host-bound transfer token is not built.* If
    Render's transfers turn out to need the token, a narrow token as a
    boxd host-bound secret (C1) is the fallback this section describes.
  - *No `NODE_PROTOCOL` bump.* A machine whose aura predates R4 calls
    the hub without a step, and the hub refuses it with "Update this
    machine's aura". A local call with a step is refused.
  - *No inbox line on a machine:* a transfer's end shows in
    `render_network_transfer_status`, which the skill tells cloud agents
    to poll.
  - *Sizes:* a step's answer must fit under C2's 256 KiB result limit,
    so an upload from a machine is limited to about 25 GB (roughly 400
    parts with their URLs); a larger one is refused before anything is
    sent, asking to upload from the app's computer. Download plans come
    in pages, so a long job fits.

### Without API access

If Render refuses or delays API access, three things still work:

- **Assisted mode** (part of R3, built: `batch-renders` writes the note
  as `renders/RENDER-NETWORK.md`; no Render API): the agent packs and
  checks the ZIP and computes the estimate. It writes a note saying
  which file to upload, the job settings and the expected cost. The user
  uploads and submits in Render's web app or the Manager, then drops the
  frames into the workspace.
- **Cycles on Runpod**, which exists today: the `render` agent rents a
  GPU pod within Runpod's limits and runs Blender headless.
- A later look, with Render's written agreement, at the Manager's local
  API.

## 4. The vault

### Why a new crate, and what it replaces

None of the three stores in section 2 fits on its own:

- The integration store keeps one string per integration, with no
  policy, audit or metadata.
- The node vault writes plain JSON in dev mode, and any holder of the
  gateway's token can reveal any value.
- The sign-in vault is for aura's own sign-in and stays out of Postgres
  (D9).

Adding the missing pieces to `SealedSecrets` would turn one sealed file
into a database: every write rewrites the whole file, and the Postgres
copy can only ever see it as a single row. So the design is **one new
crate, `crates/store/aura-store-vault`**, kept in the hub's RocksDB.
**It absorbs `SealedSecrets`** (Phase V2), so aura ends up with two
general stores, not three:

| Store | Where | For |
|---|---|---|
| The vault (`aura-store-vault`) | The hub: user, local agents, integrations | Every integration credential, and secrets the user adds |
| The TEE vault (`SecretsVault`) | A cloud node | Unchanged, apart from risk 6 (section 6) |

The sign-in vault stays as it is. The crate depends on `aura-store-db`
(`RocksStore`, `SealCipher`), `zeroize`, `thiserror`, `serde` and
`blake3`, all of them already in the workspace. It adds no new
dependency.

### Storage

There are two new column families in the hub's store (`aura-store-db`'s
`cf`, `rocks_store/open.rs`, `migrate.rs`'s `ALL_CFS` and
`SEALED_VALUE_CFS`):

| Family | Key | Value |
|---|---|---|
| `vault` | `meta/<name>` | `EntryMeta`: kind, label, policy, cloud delivery, version, fingerprint, created/updated/rotated/last-used times, expiry |
| | `val/<name>` | The sealed value (below) |
| | `vk/<version>` | The vault key, sealed by the store key |
| `vault_audit` | big-endian `u64` seq | `AuditEvent` (below) |

- **Every value in both families is sealed by the store's cipher**, as
  in every family listed in `SEALED_VALUE_CFS`. On top of that, `val/`
  rows are sealed a second time under the vault key.
- **The hub never writes a vault row in plain text.** If the store key
  can't be read, the vault keeps entries in memory for the session and
  logs a WARN, as the integration store does today. The node vault's
  dev-mode behaviour is not copied.
- **Limits:** at most 1,000 entries, values of at most 8 KiB (the node
  vault's limit), and names matching `[a-z0-9._-]{1,128}`.
  Integrations' entries are named `integration.<id>`, such as
  `integration.render-network` or
  `integration.render-network.transfer`.
- **Writes are atomic:** a create, rotate or delete is one RocksDB
  `WriteBatch` that holds the meta row, the value row and the audit row
  together.
- All IO runs in `spawn_blocking`, as the integration store's does.

### Encryption and keys

```mermaid
flowchart TB
    SK["Store key (#93)<br/>OS keychain / key file"] -->|seals| VK["vk/version<br/>vault key, 32 random bytes"]
    SK -->|seals| META["meta/name rows,<br/>vault_audit rows"]
    VK -->|seals| VAL["val/name<br/>name + version + kind + value"]
```

- **The vault key (VK)** is 32 random bytes from
  `SealCipher::generate_key`, made the first time the vault is used. It
  is kept as `vk/<version>`, sealed by the store key. It is **never
  copied to Postgres**, in line with D7: key material stays out of
  Postgres.
- **A value** is sealed with AES-256-GCM under the VK (`SealCipher`).
  The sealed plaintext also holds the entry's name, version and kind.
  `SealCipher` takes no associated data, so on opening the vault checks
  those three against the row it read. That way a row copied over
  another entry's, or an old version put back, fails to open and is
  never used.
- **A separate VK, instead of using the store key directly,** buys three
  things:
  - `rekey` can destroy every old copy of every value, backups
    included, without re-sealing the whole store (see "Rotation and
    deletion").
  - The VK can later be replaced by a per-org key, which lets a second
    device open the vault's copy without sharing this device's store
    key.
  - Postgres copies of values stay sealed under a key Postgres never
    sees.
- **In memory:** a value is `Zeroizing`. Its `Debug` and `Display`
  print `…`, and it has no `Serialize`, so it can't end up in a JSON
  response or a record by accident. Values aren't cached: each use
  reads one row and opens it.
- **The fingerprint:** each entry's meta holds `SealCipher::digest`
  (keyed BLAKE3) of the value, cut to 8 hex characters. The panel shows
  it, so the user can tell which key is stored, or whether a rotation
  took, without anything about the value being shown.
  Its hash is keyed by the VK, so a `rekey` gives every entry a new
  fingerprint (V1 as built).

### Entries

```rust
pub enum SecretValue {
    ApiKey(Zeroizing<String>),
    UsernamePassword { username: Zeroizing<String>, password: Zeroizing<String> },
    Token { value: Zeroizing<String>, expires_at_ms: Option<u64> },
    Generic(Zeroizing<String>),
}
```

- The username is sealed with the password: a username is half of the
  credential.
- A `Token` that expires within 7 days shows as a warning in the panel,
  and once expired as `Misconfigured`.

### Who may use what

There are four kinds of caller:

| Principal | May |
|---|---|
| **The user**, through the app's UI | Create, rotate, delete, set policy, read the audit, and **reveal** after confirming |
| **An integration**, on behalf of an agent | **Use** an entry its policy names, inside `call_tool` or `health`, for that one call |
| **The hub's cloud sync** | Read an entry whose delivery is `HostBound`, to set the boxd secret |
| **The Postgres sync** | Copy rows as stored. It never opens a value |

- **An entry's policy** has two parts:
  - The **integrations** that may use it. By default that is only the
    integration that owns it.
  - The **agents and channels** on whose behalf they may use it.
    `Access` (`AllAgents`, or `Only { agents, channels }`) moves from
    `aura-engine-integrations` to `aura-core-types`, so that both crates
    use one type.

  Both parts are checked on every use, and a refusal is audited as
  `deny`.
- **Agents use secrets but never see them.** No agent tool reads the
  vault. A secret is never a tool argument or a tool result, so it never
  reaches the model's context, the record, traces, session checkpoints
  or their Postgres copies. That is what integration tools already do
  with their keys. The vault makes it a rule, with one exception that
  the user decides on: phase X (section 5).
- **Reveal** is UI-only:
  - It takes a `RevealGrant` that only `aura-app`'s UI action builds,
    after the user types the entry's name to confirm.
  - It copies the value to the clipboard, never draws it, and audits
    `reveal`.
  - No HTTP route or CLI command reveals.
- **The API**, in outline:

  ```rust
  impl Vault {
      pub fn put(&self, name: &EntryName, value: SecretValue, meta: NewMeta, by: &Principal) -> Result<EntryMeta, VaultError>;
      pub fn rotate(&self, name: &EntryName, value: SecretValue, by: &Principal) -> Result<EntryMeta, VaultError>;
      pub fn use_secret(&self, name: &EntryName, by: &UseContext) -> Result<SecretValue, VaultError>;
      pub fn reveal(&self, name: &EntryName, grant: RevealGrant) -> Result<SecretValue, VaultError>;
      pub fn delete(&self, name: &EntryName, by: &Principal) -> Result<bool, VaultError>;
      pub fn list(&self) -> Result<Vec<EntryMeta>, VaultError>;
      pub fn audit(&self, filter: &AuditFilter) -> Result<Vec<AuditEvent>, VaultError>;
      pub fn rekey(&self, by: &Principal) -> Result<RekeyStats, VaultError>;
  }
  ```

  `VaultError` comes from `thiserror`. Each variant names the entry and
  never carries a value.

### Cloud machines: how a VM gets a secret

Each entry says how it may reach a cloud machine:

| `CloudDelivery` | What the machine holds | Used for |
|---|---|---|
| `Never` (default) | Nothing | Account-level credentials: Render's main token, Runpod's key, boxd's key |
| `HostBound { env, hosts }` | A boxd `bxds_` placeholder in `env` | Narrow tokens the machine must send itself, such as Render's transfer token |
| `Proxy` | Nothing; the machine's tool calls run on the hub (C2) | Every spending call |

The rule behind the table: **no secret ever reaches a VM in the clear.**
Anything readable on the machine can be read by the agent working there,
and an agent can be talked into sending it somewhere. With host-bound
delivery the value travels only between boxd's proxy and the bound
hosts, and only in headers.

Even so, a placeholder can still be *used* by any process on the
machine to call those hosts. That is why host-bound entries are narrow
tokens, never account tokens.

- `HostBound` finally implements the integration manifest's
  `CloudDelivery::HostBound`. It reuses the plan-token machinery
  (`PlanSync`'s pattern):
  - An `EntrySync` sets one boxd secret per owner and entry,
    `aura-vault-<owner>-<name>`, bound to `hosts` and replaced in
    headers only.
  - It is attached at placement only to machines whose agent the
    entry's policy allows.
  - It is rewritten only when the value's hash changes, keeping the
    placeholder, so a rotation reaches running machines on their next
    request.
  - It is removed when the entry is deleted.
  - **As built (C1):** the secret is `AURAV_<owner8>_<install6>_<ENV>`
    (`names::vault_secret`), a prefix of its own so it never passes for
    a plan secret. boxd shows a machine its secrets under their own
    names, so the claim carries `vault_env` (`VaultEnv { env, secret }`);
    `aura node claim` reads each secret's `bxds_` placeholder (refusing
    anything else, or another owner's secret), and the node exports it
    under `env` to every process it starts for an agent (`run_command`
    and the terminal). The vault is read only through
    `Vault::deliver`, which refuses an entry that isn't host-bound and
    audits `deliver`; removals audit `undeliver`.
  - **As built:** access is checked for the machine's agent alone: a
    placement carries no channel, so an entry limited to channels
    reaches no machine until its access names the agent. The hub's
    two-minute plans tick also rewrites changed values and brings each
    placed agent's machine the entries it may use now.
- **Nothing is written to disk or logged on the way:**
  - The value goes from the vault straight into `HostSecret` (whose
    `Debug` hides the value) and boxd's gRPC call.
  - The sync keeps only a hash.
  - A failure records the entry's name and boxd's status, never the
    request.

### Rotation, expiry and deletion

- **Rotate:**
  - For an integration's entry, rotating runs the integration's health
    check with the new value and stores it only if the check passes,
    exactly as Connect does today.
  - The version goes up by one, and the audit records the old and new
    fingerprints.
  - The panel then says to revoke the old token at the service: Render
    can't report which tokens are in use.
- **Delete:**
  - The meta row, the value row and an audit row go in one batch.
  - The boxd secret is then removed. If boxd fails, the removal is
    queued, retried, and shown in the panel until it succeeds.
  - The Postgres copy loses the rows on the next sync pass.
- **`rekey`:**
  - It makes a new VK, re-seals every value in one batch, and deletes
    the old `vk/` row.
  - Every older copy of a value (Postgres rows, Postgres backups, disk
    snapshots) was sealed under a key that no longer exists, so they are
    unreadable from then on. **That is how a secret is shredded.**
  - It is offered in the VAULT view, and runs after a suspected leak.

### Audit

- **What is recorded:** each `vault_audit` row is an `AuditEvent { seq,
  ms, action, name?, principal, fingerprint?, previous_fingerprint?,
  reason?, count }`. The outcome is the action: a refusal is a `deny`
  row whose `reason` says why (V1 as built).
  - `action` is one of `create`, `update`, `rotate`, `delete`, `use`,
    `reveal`, `deliver`, `undeliver`, `deny` or `rekey`.
  - `principal` is the user, the hub's sync, or the integration plus
    the agent and channel it acted for, and whether the agent called
    from its cloud machine (C2).
  - **No event holds a value**, nor anything derived from one beyond
    the 8-character fingerprint.
- **`use` events are coalesced:** one row per entry, principal and
  minute, with a count. An agent polling `job_status` every few seconds
  doesn't flood the log.
- **Retention:** 90 days. Older rows are pruned at startup and once a
  day, from the local store and, by the next sync pass, from the copy.
- **Where it shows:** the VAULT view's Audit, per entry or for all
  entries.

### Postgres: plugging into the shadow copy

The vault's Postgres side follows `docs/postgres-stores.md`, "Adding a
store", like every Phase 5 store:

- **A shadow domain,
  `aura-store-shadow/src/domains/stores/vault.rs`,** reads the `vault`
  and `vault_audit` families and returns `LocalRow`s.
  - It copies `meta/` and `val/` rows **as stored**. `val/` rows are
    still sealed under the VK, and the domain never opens them (as
    `integrations.rs` does for `secrets.sealed` today).
  - It **skips `vk/` rows** (D7).
  - The sync seals each body again and keys its digest on the sealed
    bytes, so no plaintext value reaches a sync buffer or a `verify`
    comparison.
- **What the Postgres side needs.** This is the exact list for the
  Postgres migration agent:
  0. **As built (V3):** codes 28, 29 and 30 as proposed below; the
     domains are `domains/stores/vault/` and `domains/stores/spend.rs`.
  1. **Two codes** in `repos/aura-db/crates/aura-db/src/codes.rs`. The
     proposal is `(28, "vault_entries")` and `(29, "vault_audit")`: 23
     and 24 are free too, but are left for whatever was meant to follow
     22. A third, `(30, "integration_spend")`, is for the Render spend
     ledger (section 3) if the user wants it copied. The final numbers
     are whichever are free when V3 is built.
  2. **A row and an entry** in `postgres-stores.md`, plus the domain in
     `domains/stores/mod.rs`'s `ALL`, and live tests in
     `tests/it/stores/vault.rs`.
  3. **No SQL migration:** both tables are `keyed_rows` kinds.
  4. **Opening on another device waits for the per-org key** (§6 of
     `postgres-migration.md`). Until then, the copy opens only on the
     device that wrote it, like every other sealed row, and `writer_id`
     keeps each device's copy apart. When the per-org key exists, the
     design asks for a **per-org vault key handed to devices the way
     the data key is**, replacing the per-device VK. A `rekey` moves the
     values onto it. The alternative, storing the VK wrapped under the
     data key as a row, would put key material in Postgres, which D7
     rules out.
  5. **Reads stay local.** The vault is read on every integration call,
     so it reads from RocksDB until primary mode covers keyed stores
     (Phase 4 covers only the record today).
  6. **Deletes reach the copy within one sync pass, but Postgres
     backups keep old rows.** That is acceptable only because they are
     VK-sealed: `rekey` is what shreds them. The Postgres side has to
     keep the VK out of every backup, which D7 already ensures.
  7. **Row 17 (`integration_secrets`) is retired.** Once V2 has moved
     `secrets.sealed` into the vault and renamed the file, the
     integrations store finds no file and the copy deletes the row.
     Code 17 stays assigned and is never reused.
  8. **A note for §2.2:** its planned `secrets` table belongs to the
     node's TEE vault (Phase 6 there), not to this one. The two must
     not share a code.

### Where users enter credentials

- **INTEGRATIONS stays the place for an integration's credential.**
  Connect… keeps its masked input. Behind it, the key now lands in the
  vault as `integration.<id>`, so nothing changes for the user.
- **Username and password (built):** `AuthKind::Login(LoginAuth {
  username_label, password_label, hint })` makes Connect ask twice: the username in
  plain text, then the password masked. It stores one
  `UsernamePassword` entry. `IntegrationAction`'s `Debug` already hides
  a Connect's secret and is extended to hide both fields. **As built:**
  `Secret` carries an optional username, so the login reaches the
  integration's `IntegrationContext` as one credential;
  `Registry::connect_login` checks it before storing; `VaultSecrets`
  keeps it as a `UsernamePassword` entry, and the sealed file refuses
  one (it holds one string per integration). The panel's action is
  `IntegrationAction::ConnectLogin { username, password }`, and its view
  says `takes_login` with the two prompts' labels.
- **A VAULT view** opens from "Vault ›", pinned under INTEGRATIONS'
  list, in the terminal and the desktop, using the same list and menu
  widgets. **As built (V4):** it is a mode of the Integrations app
  rather than a key button in its header, because the header and the
  app shell were being restructured (dock, Settings app) when V4 was
  built; wherever the Integrations app goes, the vault goes with it, and
  `App::open_vault` lets a host open it directly.
  - Each row shows a `StatusDot` (ok, expiring, unused for 90 days, or
    delivery failing) and the entry's name.
  - The detail line shows the kind, which integrations and agents may
    use the entry, its cloud delivery, its last use and its
    fingerprint.
  - The menu offers **Add…**, **Rotate…**, **Access**, **Cloud
    delivery**, **Audit**, **Copy value…** (the reveal, after typing
    the name) and **Delete**, plus **Rekey vault** in the header menu.
    **As built:** an entry's menu holds Rotate…, Access, Cloud delivery,
    Audit, Copy value… and Delete…; "+ Add secret…", pinned under the
    list, opens the vault's menu (Add, Audit of every entry, Rekey
    vault…, back to the integrations). Access lists "Integrations…",
    All agents, No agents and each channel by name, so no one types a
    hex id. Delete and Rekey ask for `y`. Add and Rotate of an
    `integration.<id>` entry go through Connect, so the health check
    passes before anything is stored.
  - The wiring copies Integrations': a `UiCommand::SetVault` of
    `VaultEntryView`s, which hold no value, and `UiEvent::Vault(action)`,
    whose `Debug` hides any value. A copied value comes back only as
    `UiCommand::CopySecret`, a `RevealedSecret` (zeroized, prints `…`,
    no `Serialize`) that goes to the clipboard after the next frame and
    is never drawn.
- **No `aura vault` CLI yet.** Only one process can open the RocksDB
  store, so a CLI would have to ask the running app. That waits until
  the app has a local control socket.

## 5. Phases

Each phase lands on its own through the merge queue, with its tests,
and leaves main working. The sizes mean: **S** is under a day's
agent work and one PR, **M** is one or two days, and **L** is several
days or crosses the hub-node protocol.

| Phase | Size | What lands | Needs |
|---|---|---|---|
| **0** | S | **The user** requests API access on render.x.io (Permissions > Request API Access) and asks Render support the questions below. No code | — |
| **V1** (built) | M | `aura-store-vault`: entries, the VK, sealing with checked name/version/kind, policy, audit, `rekey`, limits; the `vault` and `vault_audit` families. Unit tests (round-trips, swapped rows refused, atomic batches, audit has no value, retention), not yet wired into the app. `Access` moved to `aura-core-types` here, since the policy needs it | — |
| **V2** (built) | M | Integrations move to the vault: `VaultSecrets: SecretStore`; a copy-verify-switch migration of `secrets.sealed` (write each entry, read back, compare fingerprints, then rename the file to `secrets.sealed.migrated`, kept for one release); per-entry policy checked on use; `AuthKind::Login` and Connect's two prompts (`Access` already moved in V1) | V1 |
| **V3** (built) | S | The Postgres shadow domain `vault.rs`, its codes, the `postgres-stores.md` row, live tests. Done with, or by, the Postgres migration agent | V1 |
| **V4** (built) | M | The VAULT view, terminal and desktop: list, Add, Rotate, Access, Cloud delivery, Audit, Copy value, Delete, Rekey | V1 (V2 for the integration entries to show) |
| **C1** (built) | M | `CloudDelivery::HostBound` for vault entries: `EntrySync` on the `PlanSync` pattern, attachment at placement by policy, removal on delete, status in the VAULT view | V2 |
| **C2** (built) | L | Integration tools for cloud agents through the hub: tools listed in the run request, the `IntegrationCall`/`IntegrationResult` mesh frames, `NODE_PROTOCOL` raised, access and limits on the hub. Brings Runpod to cloud agents too | — (independent of the vault) |
| **R1** (built) | M | Render Network control plane: client, the manifest, Test, the Read, Spends and `cancel_job` tools, the limits and spend ledger, against a fake Render server in tests. The token lives in today's store (and in the vault once V2 lands, with no change here) | 0 |
| **R2** (built) | M | Render transfers: chunked upload, download into `renders/<job>/`, size and disk checks, background transfers with `transfer_status` and an inbox line, the workspace root in `IntegrationContext` | R1 |
| **R3** (built) | S | `render.md`, the `batch-renders` and `blender-render-settings` skills (packing, test frame, estimate, approve, download), and assisted mode; `docs/integrations.md`'s Render Network section | R1 (assisted mode needs only 0's answer) |
| **R4** (built) | M | Render for cloud agents: spending tools through C2, transfers on the node with presigned URLs or the host-bound transfer token | R2, C1, C2 |
| **X** | L | *Optional:* `run_command` gets `secrets: [name]`, injected as env variables for that command, with every form of the value (plain, base64, URL-encoded) replaced by `[secret:name]` in its output. Breaks "agents never see secrets" (section 4), so only if the user wants it | V2 |

**The questions Phase 0 asks Render:**
- the API reference (base URL, endpoints, errors and rate limits);
- which scopes each call needs;
- whether a job's cost and an estimate can be read;
- whether uploads and downloads use presigned URLs, and whether uploads
  can resume;
- when credits are charged (at render or at approval);
- how long download links last;
- whether a narrower token can upload and download but not create jobs;
- whether their terms allow jobs submitted by AI agents.

### What runs in parallel

```mermaid
flowchart LR
    subgraph Vault track
        V1 --> V2 & V3 & V4
        V2 --> C1
    end
    subgraph Render track
        P0[0: API access] --> R1 --> R2 --> R4
        R1 --> R3
    end
    C2[C2: hub-run tools] --> R4
    C1 --> R4
    V2 --> X
```

- **The vault track and the Render track run in parallel from the
  start.** R1 needs only an API token, which today's integration store
  holds. V2 later moves that token into the vault without touching R1's
  code.
- **C2 can start any time.** It is the largest phase, and nothing but R4
  waits on it.
- **After V1, V2, V3 and V4 run in parallel.** Two pairs share files:
  - V2 and V4 both touch `aura-ui`'s events and the Integrations panel.
    The one that lands second merges the other's lines.
  - V1 adds to `aura-store-db`'s column-family lists (`cf`, `open.rs`,
    `migrate.rs`). Any other branch adding a family at the same time
    has to agree with it which lands first.
- **Phase 0 is a wait on Render, not work.** If it takes weeks, the
  vault track and C2 keep going, and R3's assisted mode gives the user
  something useful in the meantime.

## 6. Risks

1. **Render refuses API access or is slow to grant it.** R1, R2 and R4
   can't start. *Mitigation:* the vault and C2 don't depend on Render,
   and assisted mode plus Cycles on Runpod cover rendering in the
   meantime.
2. **The API is undocumented and may change.** Even with access, the
   reference may come from support rather than a versioned spec.
   *Mitigation:* one client module, tests against a recorded fake
   server, and an error on any unknown response shape rather than a
   guess. Test in the panel shows a break at once.
3. **Overspend is real money: credits can't be refunded.** *Mitigation:*
   the prepaid balance as the ceiling, limits checked at every approval
   level, unknown estimates refused, approval off by default, the
   ledger's month limit, and the 1.5× watchdog. Estimates are still only
   estimates, so a job can overrun by up to the watchdog's margin before
   it is cancelled.
4. **A secret leaks into the model's context or the record.** For
   example, a tool echoes a request that holds the header, or a service
   puts the token in an error message. *Mitigation:* the rule that
   secrets are never tool arguments or results; `IntegrationContext::send`
   already keeps only the service's message, cut to 200 characters; and
   a test per integration that its errors and results never contain the
   test key. Phase X weakens this, which is why it is optional.
5. **Losing the store key loses every secret.** The keychain entry or
   the key file is the root of the VK. *Mitigation:* none can recover
   it, by design. The VAULT view says so. The user re-enters keys at the
   services (each service is the backup), and the panel lists which
   entries failed to open.
6. **The node vault writes plain JSON in dev mode.** This isn't the hub
   vault's problem, but it is the same word for a weaker thing.
   *Mitigation:* a small follow-up refuses `PUT /secrets` in dev mode
   unless `AURA_ALLOW_PLAINTEXT_SECRETS=1`, and the docs stop calling
   both "the vault".
7. **A host-bound token can be used by any process on the VM.** boxd
   keeps the value off the machine, but not the ability to use it.
   *Mitigation:* only narrow tokens are host-bound (Render's transfer
   token can't create jobs), and spend always goes through the hub.
8. **Postgres copies open only on the device that wrote them** until
   the per-org key exists (section 4, "Postgres", item 4). A user who
   loses the device loses the vault, not just the copy. This is the same
   limit every sealed store has today.
9. **One process opens RocksDB.** The vault can't be edited from a
   second process (no CLI, no `aura -p` editing). *Mitigation:* the UI
   is the only editor until the app has a local control socket.
10. **The 500-line file limit.** The vault, the Render client and the
    transfer runner each have to be module directories from the start
    (`vault/{entry,seal,policy,audit,rekey}.rs`,
    `render_network/{client,limits,ledger,transfer,tools}/`), or they
    will be split under pressure later.

## 7. Decisions for the user

Each decision has a recommendation, which the phases above assume.

None had been answered when building went on past R1, so on 2 December
2026 each was taken as recommended. The **Chosen** line under each says
what was done; the user can change any of them, and the line names what
would change.

1. **Request Render API access, and don't reverse-engineer the private
   API.** *Recommended:* yes to both. Phase 0 is yours: the button is on
   render.x.io under Permissions, and support needs to be told the use
   (an agent harness submitting Blender, Octane and Redshift jobs).
   - **Chosen:** yes to both. The user has a token now, but no API
     reference yet, so `UnpublishedApi` stays the backend and no
     endpoint is guessed. Changing it would mean a client for
     `render-api.x.io`, which this doc rules out.
2. **Sign in to Render with a scoped access token only, never the OTOY
   password.** *Recommended:* token only. The vault will support
   usernames and passwords for services that need them, but Render
   doesn't.
   - **Chosen:** token only, as R1 already works. Changing it would
     store a `UsernamePassword` entry for Render (V2's `AuthKind::Login`).
3. **A new vault crate that takes over the integration keys,** rather
   than growing `SealedSecrets` or using the node's TEE vault on the
   hub. *Recommended:* the new crate, for two general stores instead of
   three.
   - **Chosen:** the new crate, `aura-store-vault` (V1, built). V2 moves
     `secrets.sealed` into it.
4. **How cloud agents get Render:** spending through the hub (C2) plus a
   narrow host-bound transfer token (C1), or local agents only for now.
   *Recommended:* local only first (R1 to R3). R4 comes once C1 and C2
   have landed for other reasons, since C2 also brings Runpod to cloud
   agents.
   - **Chosen:** local agents only first, then R4 once C1 and C2 had
     landed. **As built (R4):** spending through the hub (C2), and
     transfers on the machine with presigned URLs the hub asks Render
     for, so no token reaches the machine; the narrow host-bound
     transfer token is the fallback, not built. The account token stays
     `CloudDelivery::Never`. Changing it back means setting the
     manifest's `cloud_tools` to `Never`.
5. **Default spend limits:** 25 credits (€25) per job, 100 per month,
   250 frames, Economy tier only, 2 GPUs, VRAM up to 11 GB, approval
   off, 10 GB uploads and 20 GB downloads. *Recommended:* these. Raise
   them in the panel per project.
   - **Chosen:** these defaults, which R1 already ships in
     `SpendLimits`. Changing them is a settings edit, not code.
6. **Agents use secrets but never see them, and is phase X wanted?**
   Phase X passes secrets to shell commands, which lets an agent read
   them. *Recommended:* keep "never see"; don't build X until a
   concrete need appears.
   - **Chosen:** agents never see secrets, and X is not built. The
     vault has no agent tool and `SecretValue` has no `Serialize`.
     Building X later is phase X as written.
7. **How long to keep the audit log.** *Recommended:* 90 days, locally
   and in the copy.
   - **Chosen:** 90 days (`AUDIT_RETENTION_MS` in `aura-store-vault`),
     pruned when the vault opens and once a day. V3's copy follows the
     local rows.
8. **Copy the Render spend ledger to Postgres** (a third code)?
   *Recommended:* yes. It is small, and it lets the month's limit
   follow the user once primary mode covers keyed stores.
   - **Chosen:** yes. V3 adds `integration_spend` as a third code next
     to the vault's two. Changing it means leaving that code out.
