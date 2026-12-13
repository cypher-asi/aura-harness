# Aura in the cloud, activated by zID

Status: **approved design; P1 to P5 and P8a built, the rest to
come.** Phases P1 to P13 below land one at a time through the merge
queue, smallest useful step first. Each phase leaves main working and
says what the user can do afterwards that they couldn't before.

The goal: **the user can close their laptop and everything carries on.**
Coordinators, channels, todos, the merge queue, builds, schedules and every
agent's turns keep running in the cloud. Any device (the desktop, the
phone and later the web) attaches to the same cloud state after signing in
with zID. Cloud functions are turned on by a zID sign-in: no zID session
means no cloud functions, and signing in on a device attaches it to that
user's cloud hub.

It builds on:

- [merge-queue-runner.md](merge-queue-runner.md) and
  [merge-queue-roadmap.md](merge-queue-roadmap.md): the runner is already
  an always-on aura node on a boxd machine under systemd, and is the
  model for every machine here;
- [postgres-migration.md](postgres-migration.md): the record copy and the
  shadow sync of the other stores;
- [render-network-and-vault.md](render-network-and-vault.md): the vault,
  and C2, through which cloud agents reach integrations via the hub;
- [workflows.md](workflows.md), [app-supervisor.md](app-supervisor.md),
  [local-git.md](local-git.md), [native-app.md](native-app.md);
- aura-api (`repos/aura-api/README.md`): zID sign-in checks, Notes sync,
  uploads and the device relay.

## 1. What ties Aura to the laptop today

| Tie | Where | Effect |
|---|---|---|
| **Builds** | `~/.aura/cloud/bin/aura`, `fleet/build_upload.rs` | Every new cloud machine must run exactly the hub's cloud build. Unless the hub adopted the merge queue runner's cached build (clean tree, at a commit the runner built, runner awake: `snapshots/adopt.rs`), the hub uploads its own build to each machine: about 59 MiB gzipped, two at a time (`BUILD_UPLOADS_AT_ONCE`), limited to `CREATE_TIMEOUT` plus the bytes at 512 KiB/s (about 298 s). On a slow uplink, starts fail with `UploadFileStream failed (Cancelled): Timeout expired`. |
| **The hub** | `aura-app` `session::start` (`session/mod.rs`) | The event loop and the `CloudHub` run only inside the desktop or terminal app. `aura run --ui none` starts a node, not a hub. Closing the app stops coordination: channels, mail between agents, todos, schedules, C2 integration calls ("no link to the app") and plan token refreshes. |
| **Credentials** | OS keychain, `~/.aura/auth`, `~/.aura/.env`, `~/.aura/github-app.pem`, the hub's `vault` family | The zID session, Claude/ChatGPT/OpenRouter plan tokens (Claude's last about 4 h, ChatGPT's about 1 h), `BOXD_API_KEY`, the GitHub App key (installation tokens last 30 to 60 min), the `gh` login, integration secrets, the vault key and the store key. Only the laptop holds and refreshes them. |
| **State** | `D/db` (RocksDB), `D/inbox-owed.json`, `D/sessions/`, `D/checkpoints/`, `AURA_HOME` | Channels, inboxes, todos, memories, placements. The Postgres copy goes one way and its bodies are sealed with this device's store key (`aura-store-shadow`), so no other machine can read it. The per-org data key isn't built. |
| **Merge queue** | `aura-app` `event_loop/factory/runner/` | The cloud runner owns landing. Since P8a nothing automatic hands it back to the laptop: a broken runner is recycled, then replaced. The app still keeps a mirror (the view until P8b) and the supervisor ladder, and the agents' queue notices come from that mirror. |
| **Workflows** | the hub's event loop, its local `api_server` | Schedules, webhooks (bound to `127.0.0.1`) and app events fire only while the app runs (workflows.md, "What can fire while the app is closed": nothing). |
| **Supervision** | `aura-desktop` `supervise/` | The app supervisor restarts the desktop app; nothing restarts a hub elsewhere. |
| **Phone** | `aura_app::phone_link` | The phone sees what the desktop publishes to aura-api every 2 s, and only while the desktop runs. It can send, allow, deny and stop. |

Measured on the user's computer (2026-12-10): `D/db` 3.0 GB, `sessions/`
657 MB, `checkpoints/` 96 MB, `uploads/` 12 MB, `inbox-owed.json` 92 KB;
`AURA_HOME/cloud` 174 MB, `runs/` 668 MB, `evals/` 928 MB. The data
folder's `worktrees/` hold 155 GB and stay where they are.

## 2. The shape

```mermaid
flowchart LR
  subgraph Devices
    D[desktop]
    P[phone]
    W[web, P12]
  end
  subgraph aura-api["aura-api (Vercel)"]
    Z[zID check]
    H[(hubs table)]
  end
  subgraph boxd["boxd: the user's account, the org Aura uses today (one org)"]
    HUB["HUB1, private, isolated, aura.role=hub:<br/>aura hub serve --cloud<br/>channels, coordinators' hub,<br/>vault, schedules, RocksDB"]
    subgraph SHARED["the org's shared machines: all the hub's fleet key reaches"]
      BLD["BLD1: build provider"]
      MRU["MRU1: merge queue runner"]
      M1["member and coordinator machines"]
    end
  end
  PG[(Postgres)]
  ZA[zauth]
  D -- "zID sign-in" --> ZA
  D -- "GET /v1/hub" --> aura-api
  D -- "WSS + zID token" --> HUB
  D -. "boxd Exec: activation, updates (the desktop's own key)" .-> HUB
  P -- "WSS + zID token" --> HUB
  W -- "WSS + zID token" --> HUB
  HUB -- "mesh, turns" --> M1
  HUB -- "build requests" --> BLD
  M1 -- "GET /v1/builds/id/packed" --> BLD
  HUB -- "page, actions" --> MRU
  HUB -- "copy, restore" --> PG
```

- **The cloud hub (`HUB1`).** A programmed agent, one per user, running
  today's hub with no UI (`aura hub serve`) on a small always-awake boxd
  machine (`S2x8`) with a persistent disk. It runs under systemd with a
  watchdog, as the merge queue runner's node does. It owns the
  `AgentHost`, channels, mesh, placements, the fleet, the vault, the
  workflow engine and the Postgres client.
- **The hub runs no agent tools and no typed commands.** It holds every
  credential the user has: a boxd key for the fleet, GitHub token minting
  through aura-api, plan tokens, the vault key and the store key. So it runs in **cloud-hub mode**
  (P6a): it has no local agent host and places every agent, coordinators
  included, on machines of their own through the existing placement path,
  as members are. A command a model chooses or a user types never runs
  next to those keys. The hub runs as its own system user without sudo,
  from a build without `local-shell`, and serves no preview links. Its
  machine is in the same boxd org as the agents' machines, but private
  to the user and isolated, while the agents' machines are shared with
  the org; the boxd key the hub holds is an `org`-kind key, which boxd
  lets reach only the org's shared machines (§5, "Which boxd key
  reaches what").
- **The build provider (`BLD1`).** One per account and region. It makes
  every build in the cloud (§3). The cloud hub runs a provider build, and
  machines run that same build, so "the hub's build" stops being a file
  on a laptop.
- **The merge queue runner (`MRU1`).** Unchanged, except that it becomes
  the only owner of its queue (P8).
- **Devices are clients.** The desktop, the phone and the web attach to
  the hub over WSS with the user's zID token (§6). With none attached,
  everything keeps running.
- **Projects come from GitHub.** The hub keeps clones on its own disk and
  seeds machines from them (`pack_project` against its clone), not from
  the user's folder. A project with no GitHub remote stays on a local hub
  (a mode, as in merge-queue-roadmap.md §2.4).

### The main choice: the hub keeps its own store

The cloud hub keeps **its own RocksDB store on its persistent disk**,
opened with the store key the laptop hands over once (§5). Postgres stays
what it is today, the verified copy, and becomes the way to restore a
lost hub.

- The move then doesn't wait on the parts of postgres-migration.md that
  aren't built: Phase 5's remaining stores, the per-org data key (§6
  there) and per-org roles (Phase 7). The hub is the store's only writer,
  so no data key needs sharing between devices.
- The handed store key also opens the record already copied to Postgres
  (sealed with that key), so the hub takes each agent's record from
  Postgres instead of over the slow uplink (P9).
- Clients never read Postgres; they read the hub. Machines never connect
  to Postgres either (D3 there).
- Rejected alternative: Postgres as the live truth for every store first.
  It is the long-term direction and stays on its own track, but it would
  put the whole Phase 5 to 7 programme and the per-org data key in front
  of the first useful cloud step.

## 3. Builds

### The setting

**No setting.** Every install gets its machines' builds from the cloud;
there is one build for everyone and no variable or flag picks another
way. `AURA_BUILD_SOURCE` existed until the one-switch change and is gone:
its `local` value only turned off the one-time push and the provider,
and the per-machine upload it fell back to is still the last fallback
below, so no one needed it (and a mistyped value broke the whole cloud
configuration).

- **From the cloud.** Builds live in the cloud. The hub works out the build's key
  from its source tree (a clean tree at a commit on origin: that commit;
  otherwise the commit plus the source delta; an installed hub without
  its source tree: its stamped `AURA_GIT_SHA`), asks the cloud store for
  it, and adopts it. Machines fetch it inside boxd's network. When the
  cloud can't make it, the hub pushes its local build **once**, and every
  machine fetches that one copy. Only when the cloud store can't be
  reached at all does a machine get the per-machine upload, and the boot
  says so.
- **The upload, as the fallback.** A local build (or adoption), then
  one upload per machine, with RUS810's reliable upload on a slow link
  (resumable, with limits from the measured rate). It serves offline
  work and a boxd account without a provider or runner on its own,
  because every miss above ends here.

The boot fact `build source` says `runner cache`, `runner cache (pushed)`,
`provider`, `provider (delta)`, `provider (pushed)` or `upload`. A boot
never fails because of the provider: every miss is the upload.

Once the hub runs in the cloud (P6a), its own build is **the same build
the desktop gives its members**: there is no separate hub build. The
desktop names that build's record (the build id, sha256, commit, the
provider or runner holding it and its capability, the same record a
member fetches its build by) each time it asks aura-api for the hub, and
the hub's machine fetches it from the holder and checks its sha256, as a
member does. Provider builds never have `local-shell` (P6a). The hub
never installs a build itself: its own boxd key can't reach `HUB1` (§5,
"Which boxd key reaches what"), and its own system user has no sudo.
aura-api installs the desktop's build when a coordinator moves to the
cloud (P6a, "The switch"); its nodes reconnect afterwards as they do
after any hub restart (`hub/reconnect.rs`). Until then the hub keeps its
build and places machines with it.

### The build provider

A programmed agent, `build-provider` (`BLD1`), on a boxd machine of its
own, following the runner's precedent: persistent disk, the node as the
systemd unit `aura-node.service`, its own state, log, HOST row and Stop.
It serves `/v1/builds/*` from the same `aura` binary, generalizing today's
`build_cache` (index, pruning, capability, fetch script).

Where builds come from, in order:

1. **From a commit (the main path).** The provider keeps a mirror of
   origin, lists the target's tip every 30 s (`git ls-remote`, as the
   runner's intake does) and pre-builds each new tip, so a build usually
   exists before anyone asks. Any commit can be requested
   (`POST /v1/builds/request`). It reads GitHub with its own read-only
   (`contents: read`) App token, held as the host-bound boxd secret
   `AURA_GHR_<install>_<repo tag>`, never the agents' repository secret.
   Builds run in a jail (`build_cache/jail.rs`): as the `aura-build`
   user in a systemd sandbox with no sudo, the node's home and cache
   hidden and a cleared environment; sources and crates are fetched
   first, and the build itself has no network. Every record is attested
   with a key the build can't reach, and the hub adopts only attested
   records (`build_cache/attest.rs`).
2. **From local source.** A hub with local commits or uncommitted changes
   sends what `delta.rs` already makes: a git bundle since the nearest
   commit origin has, and the packed changed files (never `.env` files).
   Kilobytes to a few MB, once. The provider builds that commit plus the
   delta.
3. **Pushed once.** For a build the provider can't make (a custom
   toolchain, a debugging binary) or one that failed there, the hub
   uploads its local build once and the provider serves it. N machines
   cost one upload, not N.

Keys, storage and checks:

- **`BuildKey`**: the source (a full commit, a commit plus the delta's
  blake3, or a pushed build's digest), the target
  (`x86_64-unknown-linux-gnu`, glibc at most 2.39), the profile
  (`cloud-dev` or `release`), the folder (`repos/aura-harness`) and the
  toolchain's fingerprint.
- **Index**: keys map to a build id, the first 16 hex of the binary's
  blake3, as the hub and nodes compare today. Builds are kept as
  `<build>.gz` with `index.json` version 2 (version 1 still read); LRU
  pruning keeps today's 40 builds and 3 GiB and never prunes the newest
  build or one in use.
- **Provenance**: each record says whether the provider built it from a
  commit, from a delta, or an install pushed it, with its build log.
- **Checks, unchanged**: the hub checks blake3 against the id and sha256
  against the index before adopting; a machine checks the sha256 the hub
  sends on `Exec` stdin, never the provider's own word; `--help` and
  `aura node protocol` run before install.
- **Pull**: machines `curl` `GET /v1/builds/<id>/packed` inside boxd's
  network with a per-build capability on stdin (`build_cache/fetch.rs`):
  a second or two instead of minutes.
- **Wake**: the hub wakes the provider before a placement.
  Today's adoption never wakes the runner.

| Option | Speed for machines | Cost | Verdict |
|---|---|---|---|
| The runner's cache (today) | Fast when it hits | none extra | Misses after every landing and on any dirty tree; couples landing and building |
| **Own machine, `BLD1` (chosen)** | Fast, same network | about €2 to €4 a month hibernated, about €0.45 to €0.55 an hour building on `S8x32` | Fixes the misses, frees the runner |
| Object storage plus GitHub Actions | Slower: egress into boxd | a new credential, Actions minutes | Only as a cross-region backup later |
| Builds baked into snapshots | Instant boot | snapshot storage | A later optimization on top of `BLD1` |

### Project history for snapshots and fresh placements

The hub selects the commit before transfer. For a snapshot this is the
resolved origin target, not local edits. For a clean working tree a new
agent uses the published HEAD, or the origin target for a channel member.
The destination reuses an existing commit or fetches its full object ID
from the canonical GitHub HTTPS URL, then verifies its type. It does not
follow a moving branch for a new checkout. Previously pushed agent branches
still resume. A cold builder stages the fetch separately and retains no
remote. Only access already available on that machine is used: no token,
credential helper or additional grant is sent to a builder.

Success skips both bundle creation and history upload. If the origin is
unsupported or inaccessible, or the fetch times out, the hub uses the
existing bundle path (incremental on warm snapshots when possible).
Unpublished local HEADs and dirty placements also use that path; uncommitted
work stays on the hub. A snapshot rejects a fallback bundle advertising a
different revision rather than labeling it with the original pin.

## 4. zID turns the cloud on

### The rule

- No zID session, no cloud functions: `/cloud`, placements, the merge
  queue runner's start, the build provider and the cloud hub all refuse
  with "Sign in with zID to use cloud" (`aura login`). Local agents keep
  working without a sign-in, as today.
- Signing in on a device attaches it to that user's cloud hub, if they
  have one; signing out detaches it and stops nothing in the cloud.
- `AURA_CLOUD_REQUIRE_ZID=0` lifts the rule for development and the
  fake-provider tests only; it is documented as such and never set in a
  release.

### Identity to hub

aura-api already checks zauth tokens (EdDSA JWTs against zauth's JWKS),
makes the user and their personal org on first sign-in (D5) and runs the
relay. It gets one table and three routes:

- **`hubs`**, served by the live aura-api today: one row of aura-db's
  `keyed_rows` per user and org under table code 52 (`aura-api`
  `hubs/mod.rs`), so no migration of its own; row-level security keeps
  every other tenant's row out of reach. The row holds `hub_id`
  (UUIDv7), `org_id`, `user_id`, `kind` (`local`
  or `cloud`), `state` (`activating`, `active`, `moving`, `retired`),
  `device_id` for a local hub, the boxd `machine` and `region`, the node
  `domain`, `wire_version`, `public_key` (the hub's X25519 key for sealed
  handoffs), `session_id` (the zID session that registered the row,
  taken from the caller's token, never the body), `created_at` and
  `last_seen_at`. One active hub per user per org (one key per user).
  A cloud hub holds no zID session (it refuses to start with one); it
  signs in with its grant (`docs/cloud-isolation.md` I3).
- **`GET /v1/hub`**: the caller's active hub, or 404.
- **`POST /v1/hub`**: register or replace it, with a user's zID token
  only. The device that activates a cloud hub registers it, as a device
  registers its local hub. A live hub is replaced only by a token of
  the row's `session_id` (or a local hub's own device) with a sign-in
  under 10 minutes old; any sign-in of the user replaces one that is
  activating, retired or silent for 10 minutes.
- **`POST /v1/hub/heartbeat`**: the hub calls it every minute, a cloud
  hub with its hub token (`hub:self`); it sets `last_seen_at` and
  `wire_version`, so clients can tell a hub that is down from one that
  is busy.
- **`DELETE /v1/hub`**: retire it.

Every route takes the zID bearer (the heartbeat a hub token too), makes
the caller's account on first use as `POST /v1/sign-in` does, and sees
only the caller's own rows: another user's hub is a 404, another org's
invisible.

The local hub registers itself too (P3), so a phone finds "the hub"
whether it runs on the laptop or in the cloud, and moving it is changing
one row.

### Activation

Every hub is made by **aura-api, in one central boxd account** (C17):
never a boxd account, org or key per user, and no boxd key on the
user's computer for it. The central account's key is aura-api's
`BOXD_API_KEY`, a production variable of the Vercel project; it never
reaches a desktop or a hub (`repos/aura-api/README.md`, "Cloud hubs").

1. `aura login`, then `GET /v1/hub`. A running cloud hub is used as it
   is.
2. With none, the coordinator's switch flipped to the cloud (or
   `aura cloud activate`, for scripts) calls `POST /v1/hub/cloud` with
   the user's own zauth token, renewed before each call, and again every
   few seconds until the answer is `ready` or `failed`. There is no
   prompt: the flip is the request.
3. aura-api, with the central key, makes the user's machine
   `aura-hub-<user id>`: private (not shared), isolated, labelled
   `aura.role=hub` and `aura.user=<user id>`, one per user. It installs
   the cloud build the desktop's members run, which the desktop names
   in the request: `HUB1` fetches it from the org's build provider or
   runner holding it (aura-api reads the holder from boxd and checks it
   is a shared `build-provider` or `queue-runner`), checks its sha256,
   and the build's own `aura hub cloud-setup` installs the unit and runs
   the hub's checks.
   It mints the hub's `org`-kind key, checks the fence with it, and hands
   it over on `Exec` stdin (P6a). Each poll runs about 18 s of steps,
   since a Vercel Function does no work after it answers.
4. The hub makes an Ed25519 key pair of its own (`aura hub key`), and
   aura-api, serving the user's own fresh sign-in, registers the `hubs`
   row and writes a **hub grant** for that key. The hub exchanges it for
   15-minute hub tokens bound to its key with DPoP proofs, so it holds
   **no zID session**, no service key and no `DATABASE_URL`
   (`docs/cloud-isolation.md` D1, D3, D4, I3).
5. A failed attempt destroys what it made (machine, keys, grant, row).
   At most 3 attempts per user a day; an attempt is given up after
   20 minutes. `DELETE /v1/hub/cloud` destroys a made hub.

Before this, the device made the hub in the user's own boxd account with
its own `BOXD_API_KEY` (P6a-3's `aura cloud activate`, below). That path
is gone: `aura cloud activate` now calls aura-api too.

### Securing it

- **Clients** present their zID access token on the WSS upgrade and again
  whenever they refresh it. The hub checks it against zauth's JWKS
  itself, with the same code aura-api uses, moved into a small crate,
  **`aura-zauth`** (no aura dependencies; in aura-api's workspace, the
  harness depending on it by path, as it does on `aura-db`). The hub lets
  in only its owner: the token's subject must be the `user_id` in its
  `hubs` row. The checks are aura-api's: EdDSA with a `kid` from the
  JWKS, `iss`, `aud`, `exp` and `nbf`, and introspection cached for
  60 s, so a revoked session is refused within a minute. Access tokens
  last about 15 minutes; a client sends each new one on the open socket,
  and the hub closes a socket whose token expired or was revoked.
- **Sign-out and revocation.** Signing out on a device detaches it at
  once. Revoking the hub's grant (`/cloud revoke-hub`, I9) stops its
  tokens within 60 s, and every client shows "Re-activate your cloud hub
  with zID".
- **What answers without a zID token**: on the hub's domain, only
  webhooks (P10), each with its own per-hook secret. **Preview links are
  not served by the hub** (P6a). Each stays where it is today: a gate on
  the agent's own machine with its own per-link token, reached through a
  named boxd proxy to that machine. The hub only opens and closes those
  proxies through the boxd API (`hub/previews.rs`). It never serves,
  forwards or tunnels preview traffic, and its own machine has no gate
  and no preview route.
- **The hub holds no zID session.** It signs in to aura-api with its
  grant and its own key (`docs/cloud-isolation.md` D3, D4, I3); the door's owner comes from the grant. A
  cloud hub refuses to start with a zID session on disk (I3). This
  replaces the earlier second OPAQUE sign-in and the question of a zauth
  machine key, both dropped.
- **Transport.** WSS to the hub's boxd proxy domain (TLS by boxd). The
  hub's domain and public key come from the `hubs` row, read with the
  user's token; a device refuses a hub whose domain isn't in its row.
- **What aura-api never holds**: the store key, the vault key, plan
  tokens or any boxd key. It knows where the hub is, not what it keeps.
- **What the hub never holds**: an internal or service key to aura-api
  or the database. Everything the hub sends aura-api (`hubs`
  registration, heartbeat, the record copy) goes with a hub token issued
  for its owner, scoped to that user's rows and bound to the hub's own
  key (`docs/cloud-isolation.md` D1, D3, I2 to I4). Until I2 and I3
  land, a cloud hub makes no aura-api call at all, and nothing in P6a
  adds a shared secret or service credential.

## 5. Credentials

Each moves once, in one sealed bundle, at activation (P6b). The hub then
becomes the **only** refresher of each token: a refresh revokes the token
it replaces, so two refreshers would cut each other off.

| Credential | Today | In the cloud |
|---|---|---|
| zID session | keychain, `~/.aura/auth` | Each device keeps its own; the hub holds none, only its grant and its own key (§4, `docs/cloud-isolation.md` D4) |
| Claude, ChatGPT, OpenRouter plans | keychain, `~/.aura/auth`, refreshed by the app | Handed over; the hub refreshes them (Claude about 4 h, ChatGPT about 1 h) and rotates the machines' host-bound secrets as the app does today. The device marks them "held by your cloud hub" and stops refreshing |
| `BOXD_API_KEY` | `~/.aura/.env` | Stays on the device, only for what already uses it (placing agents from a desktop's own hub). Making the hub doesn't need it: aura-api makes `HUB1` with the central account's key, its own `BOXD_API_KEY`, which never leaves aura-api. Never handed over. The hub gets a key of its own instead, an `org`-kind key minted for it (below) |
| GitHub App key | aura-api (Aura's one App; `~/.aura/github-app.pem` only for a self-hosted App) | Not on the hub: the hub asks aura-api for one-repository installation tokens (30 to 60 min) for machines and the runner with its hub token (`hub:github`), and aura-api mints only while the user's linked GitHub account can push (§5, "GitHub: one App") |
| `gh` login | `gh auth` on the laptop | Not moved. The runner already has its own GitHub access; the REPO tab reads through the App's token |
| Integration secrets | `vault` family, `integrations/secrets.sealed` | The hub's vault, unchanged format; C2 calls run there |
| Vault key, store key | keychain or the `0600` key file (#93) | Handed over; on the hub, a `0600` key file on its persistent disk, wrapped in P13 |
| `DATABASE_URL` | `.env` | **Never on the hub** (C31): the hub holds no internal or service key to aura-api or the database. How the hub reaches the Postgres copy with its owner's zID token instead is `docs/cloud-isolation.md` (RUS850) |

The handoff:

0. Before sealing anything, the device checks over boxd `Exec`, with its
   own `BOXD_API_KEY`, that the
   hub is in cloud-hub mode (P6a): its unit runs `aura hub serve --cloud`
   as the system user `aura-hub`, `sudo -l -U aura-hub` grants nothing,
   and the installed build reports no `local-shell`. It also checks with
   `GetVm` that `HUB1` is isolated, private (not shared) and labelled
   `aura.role=hub`.
   On any other answer the handoff stops and nothing leaves the device.
1. `aura hub serve --activate` makes an X25519 key pair on the hub's disk
   and prints the public key, which the device reads over boxd `Exec`
   (authenticated by the device's own boxd key) and checks against what
   the hub wrote to its `hubs` row.
2. The device seals the bundle to that key (X25519 + AES-256-GCM, with the
   hub id and a version as associated data) and writes it to the hub on
   `Exec` stdin. Nothing is written in the clear or put in the machine's
   environment (`machine_env.rs`).
3. The hub opens it, stores each secret in its vault, and records every
   entry as a `handoff` row in the vault's audit log.
4. Once the hub confirms, the device deletes its copies of the plan
   sign-ins and the GitHub App key. It keeps its own boxd key,
   `BOXD_API_KEY`, which is never in the bundle; the bundle carries the
   fleet key minted for the hub instead. A plan signed in to later on any
   device is handed straight to the hub. No database credential is in
   the bundle, and machines never get one (D3).

### Which boxd key reaches what

The hub must create, wake, update and destroy machines, so it needs a
boxd key. Before this section that was the user's own key, which can
`Exec`, as the login user with sudo, on every machine of the account,
the hub's own included: whoever copied it off the hub owned the hub,
past the `aura-hub` user split. This section settles that before P6b
moves any key.

**What boxd offers.** From its API (`proto/boxd/api/v1/api.proto`) and
how Aura calls it (`token.rs`, `boxd/`):

- *Keys are fenced to one org.* `CreateApiKey` takes the org, a kind
  and an expiry. A key never reaches another org's machines. Keys can
  expire, are listed with `last_used_at`, and `DeleteApiKey` revokes one
  at once. Aura exchanges a key for one-hour JWTs (`token.rs`).
- *Inside an org, a machine is private or shared.* A machine is private
  to the member who made it unless it is made `shared` (`CreateVm`'s
  `shared`, or `ShareVm` later by its owner). A `member` key acts as the
  user: their private machines plus the org's shared ones. An `org`-kind
  key is userless and reaches **only the org's shared machines**; only
  an org admin can make one, and what it makes is shared (`ForkVm`:
  "an org-kind credential always forks shared").
- *Nothing finer than that.* No key is limited to some machines, some
  labels, some calls or a source machine or address. A key that can
  create a machine can `Exec` on every machine it reaches, and `Exec`
  takes no user: it runs as the login user, who has passwordless sudo.
- *Only an interactive session makes an org* (`CreateOrg`): no API key
  or in-machine token can.
- *An isolated machine carries no boxd credential.* A machine that isn't
  `isolated` has the in-machine boxd CLI signed in as its owner and a
  metadata adapter that mints tokens fenced to its org
  (`AURA_CLOUD_ISOLATED` in configuration.md). An isolated machine has
  neither, and nothing can turn isolation off later. Aura's machines
  are isolated by default (`NewMachine::named`).
- *Scheduled backups* (`SetBackupSchedule`) run on boxd's side, with no
  key held anywhere.

**The design: one org, the hub private, the fleet shared.** The user
decided (C27) that the hub has no boxd org of its own: `HUB1` runs in
the org Aura already places machines in (`BOXD_ORG`, else the key's
own), next to the members, coordinators, `MRU1` and `BLD1`. The fence
between the hub and its own key is boxd's private/shared line instead
of an org:

- **`HUB1` is private and isolated.** The device creates it with its own
  `BOXD_API_KEY` (a `member` key), not shared, `isolated`, labelled
  `aura.role=hub` and `aura.install=<id>` (P6a). Only `member` keys of
  the user reach it: the desktops'. There is no separate hub org and no
  `BOXD_HUB_API_KEY`: in one org, a second desktop key would reach
  exactly what `BOXD_API_KEY` reaches.
- **The hub's fleet key is an `org`-kind key**, named
  `aura-hub-<install>`, fenced to that org, expiring after 90 days. boxd
  lets it reach only shared machines, so it never reaches private
  `HUB1`. Every machine the hub places is shared. It is minted for the
  hub, not copied: the device's own key never leaves the device, so
  revoking one never breaks the other. P6a hands it to the hub (the
  one credential a cloud hub needs to place anything); P6b moves it into
  the vault with the rest.
- **This is checked live before it is relied on** (P6a-3, then each
  P6b handoff): with the minted key, `ListVms` lists no `HUB1`, `GetVm`
  and `Exec` on `HUB1` are refused, and `CreateVm` makes a shared
  machine it can `Exec` on. If boxd answers otherwise, activation stops
  and says so; the fallback (a `member` fleet key) is the user's call,
  and "What is left" below says what it gives up.
- **The hub never `Exec`s on itself.** Its updates (§3), repairs,
  restarts, the activation and handoff checks and `/cloud deactivate`
  are done by a desktop with its own `BOXD_API_KEY`.
- **What the fleet key reaches is shown before it is minted.** The
  device lists the org's shared machines and its members
  (`GetOrgMembers`). Shared machines without this install's
  `aura.install` label are named ("Your hub's key will also reach: …"),
  as are other members of the org, who can reach the shared machines
  the hub places; the user confirms.
- **Rotation.** A desktop that attaches while the fleet key has 30 days
  or less left mints a new one, hands it over sealed as in the handoff,
  waits for the hub to confirm it (`ListVms` with the new key), then
  deletes the old one. A failed confirmation keeps the old
  key. From 14 days before expiry every client, the phone included,
  shows "Open Aura on a desktop to renew your hub's boxd key". An
  expired key stops new placements with that reason; running machines
  keep running.
- **Revocation.** `/cloud deactivate` deletes the fleet key. Deleting it
  in boxd's console cuts the hub off at once, and nothing else the user
  has stops working.

**What the org fence carried, and what carries it now.** The rules from
the security pass (c2914d1a, REV97's H2 and M1, and §5 before this
change) that leaned on `HUB1` having an org of its own:

| Rule | With its own org | In one org |
|---|---|---|
| No key the hub holds reaches `HUB1` | The fleet key was fenced to another org | The fleet key is `org`-kind and `HUB1` private: boxd's private/shared line, checked live at activation and each handoff |
| Nothing running on `HUB1` can mint a token that reaches it | Isolation, and the org | Isolation alone: `HUB1` has no in-machine CLI or metadata adapter, as before |
| No non-isolated machine's in-machine token reaches `HUB1` | Different org | Not kept by boxd: a non-isolated machine of the user's in the org has a token that acts as the user, so it reaches private `HUB1`. Activation lists the org's non-isolated machines of the user's and refuses until each is named and confirmed; Aura's own machines are all isolated |
| No other person reaches `HUB1` | The hub org had one member (`GetOrgMembers`) | `HUB1` is private: other members' keys reach only shared machines. They do reach the shared fleet, so activation names them (above) |
| The hub org holds nothing but `HUB1` | `ListVms` at activation | Dropped. Replaced by: `HUB1` is the one machine labelled `aura.role=hub` for this install, private and isolated (`GetVm`) |
| A hub whose own key reaches `HUB1` refuses to start | `GetVm` on itself with its key | Kept, the same check: with the `org`-kind key the call must be refused |
| The hub never `Exec`s or uploads on itself, even for an update | The fleet key couldn't | The fleet key can't (private `HUB1`); also a code guard: the hub's fleet code never acts on an `aura.role=hub` machine, and the orphan sweep (`fleet/teardown.rs`) touches only `aura.role=agent` machines |
| Backups of `HUB1` the fleet key can neither take nor delete (P13) | Other org | `HUB1` is private, so the `org`-kind key can't reach its backups either |
| Activation, updates and repairs need a key no hub holds | `BOXD_HUB_API_KEY`, fenced to the hub org | aura-api's central `BOXD_API_KEY`, never handed over (C17; it was the desktop's own key before) |
| The login user's sudo on `HUB1` is reached only by desktops (C24) | Only the hub-org key reached `HUB1` | Only the user's `member` keys reach private `HUB1`: the desktops' |

**What is left.** A stolen fleet key still does anything to the org's
shared machines: create, destroy and `Exec` as root on every member,
coordinator, `MRU1` and `BLD1`; spend up to the org's machine limit; use
the plan sign-ins bound to those machines (use, not read: they are
host-bound secrets); and plant a build on `BLD1` that the next hub
update would install (P13 closes that). It can't reach `HUB1`, its disk
or backups, the vault, the store key, the GitHub App key, the user's
private machines or the user's other orgs. A stolen desktop reaches
everything, as the laptop does today. If the live check finds boxd's
private/shared line doesn't hold for `org`-kind keys, or the user
chooses a `member` fleet key, a stolen fleet key is root on `HUB1` too,
and through it every credential the hub holds: the one-org design then
rests on the key never leaving the hub's vault, the 90-day expiry and
revocation, and P13's narrower keys.

**Rejected:**

- *One key for everything* (the plan before this section): any copy of
  it is root on `HUB1`.
- *A boxd org of the hub's own* (this section's earlier design): the
  user decided against a second org to make and keep (C27).
- *A second boxd account for the hub*: another sign-up and bill.
- *A `member` fleet key*: it reaches the user's private machines,
  `HUB1` included. Only a fallback, by the user's choice.
- *Labels as the fence*: boxd has no key limited by label; a label
  guards against Aura's own bugs (the orphan sweep, the hub's fleet
  code), not a thief.
- *A root updater on `HUB1` that `aura-hub` triggers*: a path from the
  hub's process to root, through a build from `BLD1`, which the fleet
  key reaches.
- *Short tokens instead of a key* (`CreateToken`): a hub that runs for
  days with no device must refresh something itself; an expiring key
  does the same with fewer moving parts.
- *An egress allowlist on `HUB1` now*: C2's integration calls reach
  every integration's host and the fleet's domains are all under
  `*.boxd.sh`, so it would narrow little. P13 revisits it.

**To ask boxd** (the user, §13). Each would narrow the fleet key further:

1. Keys limited to machines by label (`aura.install=<id>`) or to the
   machines the key created, so a stolen key reaches only Aura's
   machines, not the org's other shared ones.
2. Keys bound to a source: usable only from a named machine (as
   in-machine tokens are) or address range, so a key copied off `HUB1`
   is useless elsewhere.
3. Per-key calls or an `Exec` user: a key whose `Exec` runs as a named
   user without sudo, or that can't `Exec` at all on some machines.
4. Whether an API key may call `CreateApiKey`, with an expiry no longer
   than its own, and whether a `member` key of an admin may make an
   `org`-kind one. Until it can, the user mints the fleet key in the
   console at activation and at each rotation; P6a-3 checks this live
   first.
5. A per-key log of calls beyond `last_used_at`, to see what a key did.
6. A written promise that an `org`-kind key never reaches a private
   machine, which the one-org design rests on.

Until then, boxd's private/shared line, the 90-day expiry and
revocation are the limit (C30).

### GitHub: one App

Aura has one GitHub App, the one whose bot signs agents' commits. aura-api
holds its private key and client secret; no hub, device or machine does.
A user connects a repository from inside Aura (`/github connect`):
GitHub's install or authorize page sends them back to aura-api, which
shows the GitHub account and repositories it will link and links them on
**Connect**. From then on the user's hub, local with the zID session or
cloud with its hub token, asks aura-api for each installation token
(`POST /v1/github/token`), and aura-api mints it only while that GitHub
account can push to the repository, checked live. Members' tokens carry
Contents and Pull requests; the runner's also Commit statuses and
Workflows. A protected target (`/github protect`) requires the status
`aura/merge-queue` from the App, which only the runner's token can post,
so only the merge queue lands on it (configuration.md, "Only the merge
queue lands on `main`"). Aura's own developers connect aura-harness the
same way. A cloud hub granted before then gets `hub:github` when the user
chooses **Renew cloud hub access** on a cloud coordinator's right-click
menu in the desktop app, which extends its grant (`aura-app`
`hub_renew.rs`).

## 6. Clients

### The wire: `aura-ui-wire`

`UiCommand` (about 106 variants) and `UiEvent` (about 99) can't cross a
network today: most have no serde. A new crate, `aura-ui-wire`, carries
them over WSS:

- JSON frames, `{"v", "seq", "kind", "body"}`, versioned with
  `HUB_WIRE`. A client and a hub on different versions refuse each other
  with a clear message, and the next desktop to attach updates the hub
  (§3).
- serde derives are added to the `aura-ui` types, in groups of variants,
  one PR per group, each with a round-trip test; a variant not converted
  yet is dropped on the wire with a counted warning, so the client works
  for what is converted.
- **Replay.** The hub keeps the last 4,096 commands per client in a ring.
  A client that reconnects sends its last `seq`; the hub replays from the
  ring, or sends a fresh opening (`show_opening`, the channel list, the
  open chat) when it is too far behind.
- **Who drives.** At first one desktop drives at a time; others attach
  read-only and may take over. Each desktop's own views (tabs, selection,
  scroll) stay on it; several driving desktops come in P13.
- **Limits.** Frames up to 1 MiB (attachments go through aura-api's
  uploads, as now), at most 4 client connections per hub, a 30 s ping.

### Desktop

The desktop finds its hub through `GET /v1/hub`. With a cloud hub it
opens no store of its own: it is a client. With none, or with
`AURA_HUB=local`, it runs the hub in process as today. P5 first proves the
split against a local `aura hub serve` over loopback, without the cloud.

### Phone

The phone reads the hub's projection directly (P11), with every desktop
closed, instead of the desktop's 2 s publish to aura-api. Beyond send,
allow, deny and stop, it can open any channel's members and todos, read
the merge queue, start, stop and move members between cloud machines and
a desktop's own local hub (never onto a cloud hub itself, P6a), change a
member's model, start a channel and attach files. The relay stays
for a desktop running its own local hub.

### Web

`aura-mobile` built for `wasm32` with `aura-ui-wgpu` on WebGPU (WebGL2
fallback), served as static files at `app.aura.ai` on Vercel, signing in
with zauth OPAQUE in the browser and attaching over the same WSS (P12).

### What the user's computer still carries

The UI stream (text and events, kilobytes a second), attachments the user
adds (once, to aura-api), sign-in handoffs, the optional local git
follower's fetches, and the user's own pushes. It no longer carries builds,
seed bundles, record pages, node mirrors, mesh mail, C2 calls or token
refreshes.

## 7. Where each piece of state goes

| State | Today | In the cloud |
|---|---|---|
| Channels, members, posts, workflows | `D/db` | Hub store; Postgres copy |
| Inboxes, owed reports, todos, session checkpoints | `D/db`, `inbox-owed.json`, `sessions/` | Hub store and disk |
| Agent records | `D/db`, copied to Postgres | Hub store, taken from Postgres at the move |
| Memories | hub records; `memory_*` on nodes | Hub store; nodes' memories synced (postgres-migration.md Phase 6) |
| Merge queue view | the app's mirror | A read-only view of the runner's page, served by the hub (P8) |
| Vault, integration secrets | `vault` family | Hub vault |
| Placements, snapshots index | `AURA_HOME/cloud/*.json` | Hub disk; the hub keeps this install's id, so boxd secret names (`AURA_<owner>_<install>_CLAUDE`) stay the same |
| Permanent agent definitions, skills | `AURA_HOME/*.md`, `skills/` | Hub disk, per account |
| Schedules, webhooks, app events | the hub's event loop | The cloud hub (P10) |
| Local git agent | a hub worker on the user's checkout | Optional: the desktop's checkout follower (P7) |
| UI layout: tabs, selection, theme | `AURA_HOME` | Stays on each device |
| `local/*` models (Ollama), local-mode projects | the device | Stay local |
| Trace runs, evals, logs | `AURA_HOME/runs`, `evals`, `logs` | Stay local; new ones are made on the hub |
| Worktrees | `D/worktrees` (155 GB) | Stay local; machines work in their own clones |

## 8. Phases

Each phase is one or a few merge-queue entries that keep main green.
**P1, P2, P3 and P8 don't depend on each other** and can run side by
side. Then P4 → P5 → P6a (needs P3) → P6b → P7 → P9 → P10; P11 needs
P6a; P12 follows P11; P13 last.

**Security order** (REV97's review, findings H2 and M1). No key moves onto
a cloud hub before the hub runs no agent. So P6a carries cloud-hub mode
and the placement of coordinators, which P7 had before, and P6b (the
first phase that puts keys on the hub) depends on both having landed. P6a
also makes the hub its own user without sudo, keeps `local-shell` out of
every cloud hub build, keeps preview links off the hub, and makes `HUB1`
a private, isolated machine that the hub's own `org`-kind boxd key
can't reach. Every later
phase keeps these rules, and its tests say so where it touches them.

### P1. One build push serves every machine

On a cache miss, the hub pushes its build **once** into an awake runner's build
cache instead of uploading it to each machine: the packed build, then a
manifest (id, sha256, packed size), into the cache's `incoming/` folder.
The runner's node takes it in on the first fetch, after checking its
blake3 is its id and its sha256 the manifest's, and indexes it with
`origin: pushed` (`index.json` version 2; version 1 still reads). The hub
keeps what machines fetch it by in memory. A repo without an awake
runner, or a runner whose aura doesn't take pushes, falls back to the
per-machine upload.

**As built** (`build_cache/intake.rs`, `fleet/build_push.rs`; see
`merge-queue-runner.md` §3, "Cloud build cache"). Decisions, each
changeable:

- *The node takes the push in, not an intake command.* The node is the
  cache's only writer, so no second process races its index, and no new
  route or credential exists. The intake runs on the first fetch.
- *A push never wakes the runner.* Waking a runner the user stopped, or
  one the app is about to upgrade, would fight its supervisor; an asleep
  runner is a miss. P2's provider is woken for builds.
- *The upload is today's upload* (the same limits, two at a time). It
  gets RUS810's resumable upload when that lands; until then a push that
  times out on a slow link is a miss like any other.
- *No setting.* `AURA_BUILD_SOURCE` was read from the environment here
  and is removed since (§3): builds always come from the cloud, with the
  upload as the fallback.

- **Afterwards the user can** start a channel of N cloud members after
  main moves, on a slow uplink, with one 59 MiB upload instead of N.
- **Tests**: intake refuses a build whose digest isn't its id or whose
  sha256 isn't its manifest's, leaves a push still arriving and keeps the
  index whole; index version 2 round-trips and version 1 reads; the fake
  provider shows one push and three fetches for three placements, and the
  fallbacks (no awake runner, an older runner, a push machines
  can't fetch) each upload per machine; the node serves a pushed build on
  its first fetch and 404s one that fails its checks.
- **End to end** (user-run, recorded as a follow-up): with a dirty tree,
  start a channel of four members; the boot facts say
  `runner cache (pushed)` on all four, and `aura.log` shows one push.

### P2. Builds are made in the cloud

The `build-provider` programmed agent: its machine and systemd unit, warm
`target/`, origin mirror, tip pre-builds, build requests, delta builds,
`BuildKey`, hibernation after 30 minutes idle, its HOST row and Stop. In
`cloud` the hub requests, waits (the provider's build feed shown on the
boot) and adopts; it never compiles the cloud build locally. The runner
stops publishing once a provider is up. It lands in two entries.

**P2a, the provider service (built).** What a provider's node does, with
no machine of its own yet:

- `build_cache/key.rs`: `BuildKey` (commit, the source delta's blake3,
  folder) and its id; the triple and profile are fixed by the build
  script, the toolchain's fingerprint kept on each record.
- `build_cache/request.rs`: a hub asks by writing files into the cache's
  `requests/` folder (the delta, a bundle of commits origin lacks, then
  the request named by its key's id); the node writes an outcome the hub
  polls. A malformed request, or a delta whose blake3 isn't the key's,
  fails and is never built.
- `build_cache/delta_apply.rs`: the delta (`delta.rs`'s tar) is applied
  on top of the commit, refused whole if any entry escapes the clone or
  writes a denied file.
- `build_cache/provider.rs` and `publish.rs`: a node whose machine has
  a provider spec (`/home/boxd/aura-builds/provider.json`) runs the
  publisher over its mirror: each tick fetches origin, builds the oldest
  pending request, then the target's new tip. Records say
  `origin: requested` with their delta and toolchain; `by_commit` never
  returns a delta build.

**P2b, the provider machine and the hub (built).**

- `build_provider.rs`: the machine, found by its labels (role
  `build-provider`, the repository's tag, the install), named
  `aura-builds-<install>-<repo tag>`, `S8x32` when the quota allows,
  hibernating after 30 minutes idle.
- `hub/queue_runner/provider.rs`: `CloudHub::start_build_provider` runs
  the runner's start steps (base snapshot, the node as a systemd unit,
  resize, a claim with the repository's git access that installs the
  hub's build) without a queue or container engine, clones the mirror,
  then writes its spec. `start_own_build_provider` does that for the
  source tree the hub was built from, and marks this install's awake
  runners `provider-up`, after which they build no tips for 24 hours.
  The app calls it once per run, in the background, when it makes its
  cloud hub.
- `snapshots/adopt_provider.rs`: when the cloud build is stale, the hub
  asks the provider first (`delta::request_source`: the commit, a bundle
  of commits origin lacks, the uncommitted changes from the repository's
  top), waking it if it sleeps; a build it holds is adopted at once, one
  it lacks is requested and waited for (up to 45 minutes). Machines then
  fetch it from the provider with the boot fact `provider` or
  `provider (delta)`. A failed or timed-out request falls back to the
  runner's cache, then to a build here and its one push (P1).

Decisions, each changeable:

- *The provider builds aura only*, from the hub's own source repository,
  one per install and repository; a project's own builds stay in its
  snapshot.
- *An installed hub without a source tree starts no provider* and keeps
  P1's push. Building from its stamped `AURA_GIT_SHA` comes with P6a,
  where the hub's own build is a provider build.
- *The runner hands tips to the provider by a marker*, not by a call: a
  runner that misses it builds a tip twice, which costs time, not
  correctness.
- *The HOST tab's Builds row, `/cloud builds` and `BLD1`'s AGENTS row
  come with P6a's rows for `HUB1`*, which share the programmed-agent
  rows; until then `aura cloud status` and the boot fact show the source.

- **Afterwards the user can** work on a branch or with uncommitted changes
  and still start machines with no build upload at all.
- **Tests (P2a)**: `BuildKey` validity, id and round-trip; requests
  oldest first, malformed ones failed, the delta's hash checked; a
  provider fetches a new branch and builds a requested commit before the
  tip, builds a dirty tree from commit and delta, builds a commit only a
  bundle holds, records a failure once; a runner's publisher ignores
  requests; a hostile delta is refused whole; the node opens a provider's
  publisher from its spec only under its home.
- **Tests (P2b)**: the provider's provisioning with the fake provider;
  `BuildKey` for a clean tree, a dirty tree and an installed hub; a
  hibernated provider is woken; a failed provider build falls back to a
  push; the runner doesn't publish while a provider is up.
- **End to end** (user-run follow-up): land a commit; within the build
  time the provider holds its build; start a member: boot fact
  `provider`, nothing uploaded; after a local edit, `provider (delta)`.

### P3. zID turns cloud on

The zID rule (section 4), `aura-zauth` moved out of aura-api, the hubs
record and its `/v1/hub` routes. Built in three entries:

- **P3a**: `repos/aura-api/crates/aura-zauth`, the token check (EdDSA
  with a `kid` against the JWKS, `iss`, `aud`, `exp` and `nbf`,
  introspection, accepted sign-ins cached by fingerprint), with no Aura
  dependency; aura-api re-exports it.
- **P3b**: `GET`, `POST` and `DELETE /v1/hub` and `POST
  /v1/hub/heartbeat` (`repos/aura-api/README.md`, "Hubs"). A live hub is
  replaced only by itself (its `session_id`, or a local hub's
  `device_id`); anything else gets 409 `HUB_TAKEN` until it is retired,
  activating, or 10 minutes past its last heartbeat.
- **P3c**: `AURA_CLOUD_REQUIRE_ZID` (default on) and
  `aura_engine_cloud::zid_gate`: placing an agent or a member on a
  machine, and starting the build provider, need a zID sign-in; signed
  out, `/cloud` and `assign` say "Sign in with zID to use cloud agents".
  `aura cloud status` shows the zID identity and the hub.

Decisions, each changeable:

- *Hubs are `keyed_rows` rows, not a table of their own* (table code 52,
  key = the user's id, body = the record as JSON), as aura-api's device
  relay keeps its rows. One key per user makes "one hub per user per org"
  hold by construction, the rows get `keyed_rows`' row-level security,
  and no migration or offline query data is needed. The record's fields
  are the planned columns; a table can come when something queries
  across hubs.
- *Only new cloud work needs zID.* Machines already placed are taken
  back at a restart and brought home with `/local` without a sign-in, so
  signing out never strands work. The merge queue runner keeps starting
  without zID, also after P8 made it the queue's only owner: landing must
  not stop over a sign-in.
- *Replacing a live hub is guarded by its session, not by a check of the
  caller's token's `session_id`*: row-level security already keeps other
  users out, and the guard is against a second device of the same user
  taking over by accident. The token's `session_id` check comes with the
  hub's own session in P6a.
- *zauth machine keys exist*: aura-api's README lists "machine key" among
  zauth's sign-in methods. P6a uses one for the hub when a service can
  register its own; how it registers one is the question left for the zID
  team.
- *The local hub doesn't register itself yet*: nothing reads its row until
  a phone attaches to a hub (P11), and it would be one more call at every
  start. `aura cloud status` says "this computer" until P6a.

- **Afterwards the user can** see in `aura cloud status` who new cloud
  work runs as; signed out, cloud controls say why they're off instead of
  failing later; and any client can find a user's hub through aura-api.
- **Tests**: `aura-zauth`'s own tests (moved with it); the hubs record
  (made, replaced by itself, refused to another session, taken when
  stale, activating or retired, malformed ones refused) and the routes
  (found, heartbeat, retire, 409, another user's 404, a forged token
  401); the zID rule with and without a sign-in and with it off.
- **End to end** (user-run follow-up, once aura-api is deployed): sign
  out, `/cloud` refuses; sign in, it works; `curl /v1/hub` with the
  token answers 404 until P6a registers a hub.

### P4. The hub runs with no UI

**Built.** `aura hub serve [--dir D] [--provider P]` (`aura-app`
`hub_serve`): `session::start` with no window or terminal, every UI
command drained at once so no agent waits on a UI, stopped by `SIGTERM`
or `SIGINT` the way quitting the app is. Under systemd it says `READY=1`
once its session is open, and its freeze watchdog (`app_log::watchdog`,
which already watches the event loop) sends `WATCHDOG=1` on each tick
while nothing is stalled (`app_log/watchdog/systemd.rs`); a stalled hub
sends nothing and systemd restarts it. `aura_engine_cloud::hub_host` holds
the unit `aura-hub.service` (`Type=notify`, `WatchdogSec=120`,
`Restart=on-failure`, data in `/var/lib/aura-hub`, the store key the
`0600` file `store.key` there) and its install script, which P6a runs.
The `sd_notify` sender moved from the runner's node into
`aura_engine_cloud::sd_notify`, shared by both.

As built, the unit runs as the machine's login user (`User=@USER@`), who
has passwordless sudo: the install script itself runs `sudo`. That is
fine for a hub on the user's own box, but no cloud hub may run that way.
P6a gives the cloud hub a system user of its own before any cloud hub is
made.

Decisions, each changeable:

- *`Restart=on-failure`, not `always`*: a clean stop (a move back to the
  laptop, `/cloud deactivate`) stays stopped, as the runner's unit does.
- *The watchdog pings from the existing freeze watchdog*, not a new
  timer: it already knows when the event loop is stuck, the same signal
  the desktop's supervisor restarts on.
- *The store key is a key file on the hub's disk*: a server has no OS
  keychain to unlock, and a session waiting for an unlock would never
  open. P9 writes the laptop's key there; P13 wraps it.
- *No replay ring yet*: commands are counted and dropped. What a client
  sees on attach is rebuilt from the session by P5's wire, which needs
  serializable commands first.

- **Afterwards the user can** run their hub on a Linux box of their own
  with `aura hub serve` (or the unit), where it keeps coordinating, firing
  schedules and running turns with no app open, until P5 lets a desktop
  attach.
- **Tests**: a hub with no UI opens on a fresh folder (its key a file),
  drains what a UI would get and stops cleanly; a stalled app sends
  systemd no ping; the unit's lines (notify, watchdog, restart on
  failure, key file); the runner's watchdog tests still pass on the moved
  sender.
- **End to end** (user-run follow-up): on a Linux box, install the unit,
  `systemctl start aura-hub`, and see a scheduled workflow fire with no
  client attached; `kill -STOP` the process and see systemd restart it
  within two minutes.

### P5. The desktop attaches over the network

`aura-ui-wire` (section 6), and the desktop as a client of a hub at a
URL, first a local `aura hub serve` over loopback. In two entries:

- **P5a, the protocol is serde (built).** Every `UiCommand` and
  `UiEvent`, and every type they carry (about 130 more derives in
  `aura-ui`), so the derive covers each variant at compile time rather
  than group by group. Three variants are local only, `#[serde(skip)]`,
  and fail to serialize: `UiCommand::Terminal` (a live shell of this
  process), `UiCommand::CopySecret` (a vault value for the clipboard,
  whose `RevealedSecret` keeps having no `Serialize`) and
  `UiEvent::LoginCredentials` (a typed password). The wire drops them
  with a counted warning; the borrowed `TimelineItem` view stays as it is.
- **P5b, the wire, the door and the client (built).**
  - `crates/ui/aura-ui-wire`: `ClientFrame` (`hello`, `token`,
    `event`, `ping`) and `HubFrame` (`welcome`, `refused`, `command`,
    `detached`, `pong`) as tagged JSON, `WIRE_VERSION` 1, frames up to
    1 MiB both ways, and `Replay`, the ring of the last 4,096 encoded
    commands: a reconnecting client gets what came after its `last_seq`,
    or the whole ring (`from_start`) when it is further behind.
  - The door (`aura-app` `hub_serve/door.rs`): `aura hub serve --listen
    ADDR` serves `GET /v1/hub/wire`. A client's `hello` must come within
    10 s; its wire version is checked first, then its token by the
    `Doorman`, which for a real hub is `ZidDoorman`: `aura-zauth` (the
    check aura-api uses), and the token's subject must be the zID
    identity the hub is signed in with (`aura hub serve --listen` refuses
    to start without one). Each attached client's token is checked again
    every minute and on each refresh. One client drives at a time; a new
    driver takes over and the old one is told and stays read-only. At
    most 4 clients; one that falls behind the stream is closed and
    reconnects from the ring.
  - The client (`aura-app` `hub_client`): `aura desktop --hub URL`
    attaches as this device's zID sign-in and drives, with the same
    `UiSession` a local session has. The first attach fails loudly;
    later drops are retried with backoff from the last command seen, and
    the window shows a warning while the hub is out of reach. A fresh
    token goes up every 10 minutes. Quitting the window ends only the
    link.

Decisions, each changeable:

- *The replay is the ring, not a rebuilt opening.* A client that
  attaches late gets the last 4,096 commands, which hold the opening for
  a hub that has been quiet, and can ask for fresh lists with the events
  it already sends (refreshing agents, opening a chat). Rebuilding the
  opening on request comes with P13's per-desktop views.
- *The door has no TLS of its own*: on the cloud hub, boxd's proxy puts
  TLS in front of it (`wss://`), and on a LAN or loopback it is `ws://`.
- *The desktop drives only*: a read-only attach is in the wire
  (`drive: false`) for the phone and web (P11, P12).
- *Nothing a client sends starts a process on the hub* (REV97's review
  of P5b; C4). `UiEvent::RunCommand` (a typed `!command`) and
  `UiEvent::Terminal` (a chat's live shell) are left out of the wire:
  `aura-ui-wire`'s `refused_on_hub` names them, `ClientFrame::Event`
  neither encodes nor decodes them, and the door checks again before an
  event reaches the session. The match names every `UiEvent` variant,
  so a new event can't cross until someone decides whether it runs
  something. The desktop answers them itself: the command shows as
  failed, saying why, and the TERMINAL tab falls back to lines. Chosen
  over a door-only refusal because the wire is shared by every hub and
  client to come (phone, web). P6a may let a typed command through for
  an agent placed on its own machine, run there, once the door can check
  the placement; until then none crosses. Tests: both events fail to
  encode and to decode, and a driving client that writes them into
  frames by hand gets neither to the session while its next event
  arrives (`tests/it/hub_door.rs`).
- *The terminal UI's `--hub` waits*: the desktop window is the client
  users run; `aura run --hub` is a small follow-up on the same
  `attach_signed_in`.

Decision: *all variants at once, not in groups*. Adding the derives was
mechanical and compiled with three exceptions, so landing it whole costs
less than tracking which groups are converted.

- **Afterwards the user can** close the desktop window and reopen it
  without stopping any agent: the hub kept running and the window catches
  up.
- **Tests**: commands, nested commands and events round-trip, and the
  local-only ones never serialize; frames round-trip, are refused over
  1 MiB, and versions refuse each other naming who updates; the ring
  replays what was missed, or everything when too far behind, and drops
  local-only commands without a gap; the zID doorman lets in only the
  owner's live sign-in; against a real `hub serve` on loopback, a desktop
  attaches, is replayed the opening, drives (an event gets its answer)
  and is told when another client takes over, while a refused sign-in or
  another wire version never gets in.
- **End to end** (user-run follow-up): run `aura hub serve --listen
  127.0.0.1:8740` signed in with zID, attach `aura desktop --hub
  ws://127.0.0.1:8740`, start a turn, close the window mid-turn, reopen:
  the reply streamed meanwhile is there.

### P6a. A cloud hub, activated with zID, that runs no agent

The `hub` programmed agent: `HUB1` on `S2x8`, always awake, provider build,
systemd unit, its clones, `--activate` with its own key and grant (I3), its
`hubs` row (`kind = cloud`), and the desktop's discovery. In this phase it
runs new channels only; existing ones stay local until P9.

The hub will hold every credential the user has from P6b: a boxd key
for the fleet, the GitHub App key, plan tokens, the vault key and the
store key. So P6a also lands the five rules below (REV97's H2 and M1,
and the boxd key's reach, §5). P6b doesn't start until all of them are
on main.

**Cloud-hub mode.** `aura hub serve --cloud` (`HubMode::Cloud`) is the
only way a cloud hub runs: the unit's `ExecStart` on `HUB1` says it, and
the mode can't change while the hub runs. In it:

- *No local agent host.* The hub's `AgentHost` has no local runner, and
  every agent is placed on a machine through the existing placement path.
  That covers members, **coordinators** (placed when their channel is
  made, before its first turn), the agents of workflow runs, subagents
  that would have run in the hub, and agents taken back at a restart.
  A placement that fails leaves the agent waiting, with the reason on
  its row ("no machine: <why>"). It never falls back to running here.
- *Placing coordinators lands here, not in P7.* It is the change that
  lets a channel run on a cloud hub at all, and it must be on main before
  P6b moves any key onto the hub.
- *Refusals.* `AURA_COORDINATOR_HOST=local`, `/local` for an agent,
  `local/*` (Ollama) models and anything else that would run an agent
  in the hub's process are refused with "This hub is in the cloud; it
  runs no agents itself".
- *No typed commands on the hub.* A chat's TERMINAL tab runs on that
  chat's agent's machine (`user_terminal/machine.rs`), as a cloud agent's
  does today. `UiCommand::Terminal` (the local PTY; already local-only on
  the wire since P5a) and a channel's own terminal are refused. Nothing a
  client sends starts a process on the hub.
- *No local landing.* The hub starts no merge queue processor for any
  repo, because landing runs a project's build and tests, which is
  agent-written code. A repo with a runner lands there. `/local` and the
  runner's Stop, P8a's escape hatch, are refused on a cloud hub with a
  pointer to `aura cloud move --back`, after which the laptop's own hub
  lands. A repo without a runner, or without GitHub, stays on a device's
  local hub (C19).
- *No local git agent.* The hub's own git (its clones, `pack_project`)
  runs no code from a repository: hooks off (`core.hooksPath=/dev/null`),
  no filters, no submodules, no builds.
- *What may run in the hub's process* is code only: the hub itself,
  schedules, the mesh, placements, and C2's integration calls. A
  programmed agent that would run a model's tools is placed like any
  other agent.

**Its own user, without sudo.** `hub_host.rs` changes before any cloud
hub is made:

- The install script, run once over boxd `Exec` by the device, makes a
  system user `aura-hub` (`useradd --system --shell /usr/sbin/nologin`,
  home `/var/lib/aura-hub`). The user is in no group with sudo rights
  and has no sudoers entry.
- The unit says `User=aura-hub` and `Group=aura-hub` instead of
  `User=@USER@`. It adds `NoNewPrivileges=yes`, an empty
  `CapabilityBoundingSet=` and `AmbientCapabilities=`,
  `ProtectSystem=strict`, `ProtectHome=yes`, `PrivateTmp=yes`,
  `RestrictSUIDSGID=yes`, `UMask=0077`, and `ReadWritePaths=` limited to
  its data and log folders.
- The data folder is `0700`, and its key files `0600`, all owned by
  `aura-hub`.
- The machine's login user keeps its sudo for boxd `Exec` (activation,
  repair, the hub's updates, §3), which only the user's own `member`
  keys reach, the desktops'. The hub's process can't use it, and with
  `ProtectHome=yes` it can't read that user's home.

**Private and isolated, in the org Aura already uses** (§5, "Which boxd
key reaches what"). There is no boxd org of the hub's own (C27), so no
`BOXD_HUB_ORG` and no `BOXD_HUB_API_KEY`. *Since C17 changed, "the
device" below is aura-api with the central account's key, and "the org
Aura already uses" is that account's one org (Activation, §4); the
steps and fences are the same, run by `/v1/hub/cloud`:*

- Activation uses the device's own `BOXD_API_KEY` and the org it
  already places machines in (`BOXD_ORG`, else the key's own).
- The device creates `HUB1` there `isolated` (no in-machine boxd CLI, no
  metadata adapter, no networks; boxd allows no way back), **not
  shared**, and labelled `aura.role=hub` and `aura.install=<id>`. A
  second machine labelled `aura.role=hub` for the same install is
  refused.
- It lists the org's members and the user's non-isolated machines in
  it; any found are named and the user confirms before `HUB1` is made
  (the in-machine token of a non-isolated machine of the user's reaches
  private `HUB1`). Built in P6a-3's third entry; `--yes` confirms in a
  script.
- The hub's boxd key is the one credential P6a gives it, because a
  cloud hub can place nothing without one: an `org`-kind key named
  `aura-hub-<install>`, 90-day expiry, written by the device over `Exec`
  stdin into a `0600` file owned by `aura-hub` in the hub's data
  folder, never into the unit or the environment. P6b moves it into the
  vault with the other credentials. Every machine the hub places is
  `shared`, so the key reaches it.
- The fence is checked live before the hub gets the key: with it,
  `GetVm` and `Exec` on `HUB1` are refused and `ListVms` lists no
  `HUB1`. A key that reaches `HUB1` is never handed over, and activation
  stops saying why.
- The hub never updates or repairs itself (§3): when the provider has a
  newer build it says so to its clients, and a desktop installs it with
  its own boxd key after the same feature check. The hub's fleet code
  never acts on an `aura.role=hub` machine, and the orphan sweep touches
  only `aura.role=agent` ones.
- A hub whose own boxd key reaches `HUB1` refuses to start in cloud
  mode: at start it runs the fence check with its key against its own
  machine's name (written at the hand-over) and stops, with the reason
  in `hub.log`, if any call reaches it (built in P6a-3's third entry).

**No `local-shell` in a cloud hub build.** The hub runs a provider build
made with `--no-default-features` (`scripts/build-cloud-binary.sh`), so
its node has neither the `/ws/terminal` PTY nor the
`/ws/preview/tcp/{port}` tunnel. P6a turns that habit into a rule:

- `aura hub serve --cloud` refuses to start in a build with `local-shell`
  (a compile-time check). The reason goes to `hub.log` and becomes the
  unit's failure.
- Activation and every self-update check the build's reported features
  before installing it.
- A `BuildKey` for a hub build has no feature set to choose, so the
  provider can't make one with `local-shell`.

**Preview links stay off the hub** (§4). The hub's domain answers its
door only: the WSS upgrade with a zID token (P5b) and, from P10,
webhooks with their per-hook secrets. Preview links stay on agents'
machines, as today, each a gate with its own per-link token behind a
named boxd proxy. The hub opens and closes those proxies through the boxd
API and never carries their traffic. Since it runs no agent, nothing on
it publishes a port.

**Activation checks it all.** Before registering the `hubs` row, the
device reads over boxd `Exec`, with its own `BOXD_API_KEY`
(`hub_host::hub_checks_script`): the unit's
`ExecStart` (with `--cloud`) and `User=aura-hub`, `sudo -l -U aura-hub`
(nothing granted), and the installed build's features
(`aura hub build-features`: no `local-shell`). It reads with `GetVm`
that `HUB1` is isolated, not shared and labelled `aura.role=hub`, and
with the minted `org`-kind key that `HUB1` is out of its reach. On any
other answer it stops with the reason and registers nothing. P6b
repeats the check before it seals a key.

**Entries.** P6a lands in three: **P6a-1** the hub's own user and
hardened unit, `aura hub serve --cloud` refusing a `local-shell` build,
`aura hub build-features`, the activation check's parser, and git with
hooks off for the channel repo set-up; **P6a-2** cloud-hub mode in the
event loop (coordinators placed, nothing run in the hub, the refusals,
no local landing); **P6a-3** activation itself and the first live run
on boxd, which needs a boxd key from the user (§13).

As built in P6a-2 (`aura-app` `event_loop/cloud_mode`): the mode is set
once as the session opens. On a cloud hub, a new channel's coordinator
and every member, leads included, are cloud members from the start, and
any other agent becomes one when work first reaches it, so the work
places it through the existing `start_in_cloud` path before it runs. The
local runner (`start_work`) refuses whatever still reaches it, with the
reason in the agent's chat. `assign` with `placement: local`, `/local`,
a chat's local terminal, the runner's Stop, `/cloud stop-runner` and a
request to land locally are refused with the hub's reason, and no merge
queue processor starts. `local/*` models are already refused for cloud
agents (`cloud/submit/model.rs`). `AURA_COORDINATOR_HOST` doesn't exist
yet (P7 adds it, and a cloud hub ignores it).

Built in P6a-3's first entry (`aura-engine-cloud` `hub_host::activate`):
machines carry `shared` (`NewMachine`, `MachineInfo`, boxd's
`CreateVmRequest.shared` and `VmInfo.org`); a cloud hub's placements are
shared (`CloudConfig.shared_machines`, set only by a cloud hub); the
fake provider models an `org`-kind key (`reach_only_shared`); the orphan
sweep never takes an `aura.role=hub` machine; and activation's steps,
each failing closed: `create_hub_machine` (private, isolated, labelled,
one per install, never a fork), `install_hub_unit`, `check_hub` (the
unit, sudo, the build's features, and boxd's view of the machine),
`check_fence` (the hub's key must not get, list or `Exec` on `HUB1`) and
`hand_over_fleet_key` (on `Exec` stdin into `boxd.key`, `0600`, owned by
`aura-hub`).

Built in P6a-3's second entry: **`aura cloud activate`** runs those steps
in order from a desktop (`aura-engine-cloud` `hub_host::activate::run`,
with the device's side in `aura-app` `hub_activate`). Each step stops
the run with its reason, and nothing after it runs:

0. **The review** (built in P6a-3's third entry, below): who else in
   the org reaches the user's machines, for the user to confirm.
1. **The hub's machine.** This install's `aura.role=hub` machine if boxd
   lists one (woken if it sleeps), else a new one, `aura-hub-<install>`,
   `S2x8`, private and isolated. Never a second one for the install.
2. **The cloud build.** The device reads the sidecar of the build it
   adopted (`AURA_HOME/cloud/bin/aura.cache.json`: build id, sha256,
   holder, capability). `HUB1` fetches that build from the build
   provider, or from the runner's cache, with the capability on stdin.
   The fetch checks the sha256, and `INSTALL_BINARY` installs the build
   once it starts. A build already installed with that sha256 is kept.
   Without a sidecar the run stops: nothing is ever uploaded from the
   user's computer.
3. **The unit** (`install_hub_unit`) and 4. **the checks** (`check_hub`).
5. **The hub's own key.** By default the device mints an `org`-kind key
   named `aura-hub-<install>`, with a 90-day expiry, using its own
   `BOXD_API_KEY`. With `--admin-key-stdin` it mints with an org admin's
   key read from stdin instead. That key stays in the minting client on
   the desktop: it is never sent to `HUB1`, stored or logged. If boxd
   refuses to mint, the run stops and says how to mint one by hand, and
   `--hub-key-stdin` then takes that key. Either key goes through
   `check_fence` before `hand_over_fleet_key`. A minted key that fails
   the fence is deleted. Once the new key is on `HUB1`, older keys the
   user made under the same name are deleted. A hand-minted key is never
   deleted.
6. **The grant** (`docs/cloud-isolation.md` I3). The device registers
   the `hubs` row (`kind: cloud`, `state: activating`, the machine, its
   region and domain), or keeps the row that already names `HUB1`. It
   runs `aura hub key` as `aura-hub` on `HUB1`, grants that public key
   with the user's fresh zID token, and runs `aura hub granted` there.
   `HUB1` gets no zID session and no `DATABASE_URL`, only its id, user
   and aura-api's origin.
7. **A restart** of `aura-hub.service`, so the hub starts with its key
   and grant.

A cloud hub (`hub serve --cloud`) takes its boxd credential only from
`boxd.key`. A key in its environment, a `.env` or the Integrations
panel is ignored, because any of them could be a `member` key that
reaches `HUB1`. Without the file the hub places nothing and says why.

The user's steps by hand, for a script (the app's switch, below, needs
none of them). *Since the hub moved to Aura's account (C17), this is all
there is:*

1. Sign in with zID (`aura login`).
2. Run `aura cloud activate` (`--yes` is accepted for scripts and asks
   nothing, as nothing is asked any more). It calls aura-api's
   `POST /v1/hub/cloud` until the hub is made, printing a line per step.
   The device-key flags `--admin-key-stdin` and `--hub-key-stdin` are
   gone: no key of the user's is involved.
3. Run it again to finish or retry an attempt that stopped.

*As first built* (P6a-3's second entry, kept for the record): the device
ran these steps itself with its own boxd key, in the user's own account,
from the build it adopted and its install id, with the flags above for a
non-admin key or a hand-minted one.

Choices made in this entry (each can be changed):

- The hub's key is named after the install (`aura-hub-<install>`), not
  the hub id. The name has to stay the same across runs so a re-run
  finds the key it replaces, and a `hubs` row that is replaced gets a
  new id.
- Every run hands over a new key, so the fence is checked live with the
  key the hub actually holds, and a re-run doubles as a rotation.
- Every run ends with a restart of the hub's unit, so a new build, key
  or grant takes effect.
- Builds from the runner's cache count as cloud builds, like the
  provider's: both are made in the cloud and attested.
- Not built yet: the live run (§13).

Built in P6a-3's third entry: the two checks the second entry left out.

- **The review** (`hub_host::activate::review`, step 0). Before
  anything is made, the device reads, with its own key, who it is
  (`Whoami`), the org's roster (`GetOrgMembers`, in `BOXD_ORG` or the
  key's own org) and the machines it lists there (`ListVms`). It names
  the org's members other than the user, because they reach every
  shared machine the hub places. It also names every machine that isn't
  isolated, because such a machine holds a boxd token acting as its
  owner, and one of the user's reaches private `HUB1`. When nothing is
  found the run doesn't ask. When something is, `aura cloud activate`
  prints the list and asks `[y/N]` at a terminal, and `--yes` confirms
  without asking, for scripts. With no terminal and no `--yes`, or any
  answer but yes, the run stops with `NotConfirmed` before any machine,
  key or grant is touched. A roster or list boxd can't give stops the
  run too, without asking.
- **The hub's own check at start** (`aura-app` `hub_fence`, run by
  `aura hub serve --cloud` before the session opens). The hand-over
  also writes `HUB1`'s name, on `Exec` stdin, to `machine` in the
  hub's data folder (`HUB_MACHINE_FILE`, `0600`, owned by `aura-hub`).
  At each start a cloud hub runs activation's own `check_fence` with
  the key in `boxd.key` against that name: `GetVm`, `ListVms` and
  `Exec true` on its own machine must all be refused. If the key
  reaches the machine, the hub refuses to run, writes the reason to
  `hub.log`, and the failure is the unit's. With no `boxd.key` there is
  nothing to check, and the hub runs placing nothing, as before.

Choices made in the third entry (each can be changed):

- The run asks only when the review finds someone or something to
  name, since there is nothing to confirm otherwise.
- Shared machines that aren't isolated are named too, as "yours or
  another member's": boxd's `GetVm` doesn't say who owns a machine, and
  only the user's own reach `HUB1`. A private one the device lists is
  always the user's.
- The hub learns its machine's name from a file written at the
  hand-over, not from its hostname, which boxd doesn't promise to match
  the machine's name. A hub given its key before this entry has no such
  file, so it refuses to run until `aura cloud activate` runs again.
- The start check fails closed. A key without the machine's name, or
  an answer from boxd that isn't a refusal (an outage), also keeps the
  hub from running. The unit restarts it every 5 s
  (`Restart=on-failure`), so an outage only delays it.

**The switch** (`aura-app` `hub_switch` and
`event_loop/cloud/hub_switch.rs`; aura-api `cloud_hubs`). No build,
variable, flag or prompt picks local or cloud: a channel coordinator's
footer switch, flipped from "Run on this machine" to "Run in the cloud"
on a desktop's own hub, takes the user to the cloud, and the first flip
makes their cloud hub when they have none.

1. **The flip** asks aura-api whether the user's cloud hub runs
   (`GET /v1/hub`: a row `active` on a machine; at most 10 s, on the
   loop). If it does, the coordinator moves to a machine of its own at
   once, as any agent does.
2. **If none runs**, the coordinator moves all the same, and once its
   move ended (moved or not) a console "Making your cloud hub" in its
   chat polls `POST /v1/hub/cloud` every few seconds, with a zID token
   renewed before each call, a line per step aura-api reports, until the
   hub is made or the step that stopped says why. The hub doesn't wait
   on the move: it no longer needs anything the placement writes.
3. **Every flip to the cloud** names the cloud build the desktop gives
   its members (`CloudHub::hub_build_source`: the adopted provider or
   runner build, else the build pushed once to a runner). aura-api makes
   the hub run it: made when there is none, refreshed onto it when the
   hub runs another build, woken when it sleeps, answered `ready` at once
   when it runs that build already. The console says which build.
4. **Flipping back** brings the coordinator home as before. Once no
   other coordinator of the desktop's hub runs in the cloud, the desktop
   asks aura-api to put the cloud hub to sleep (`POST
   /v1/hub/cloud/sleep`: boxd hibernates `HUB1`, keeping its key, grant
   and row) and the chat says so; the next flip to the cloud wakes it.
   `DELETE /v1/hub/cloud` (or `/cloud revoke-hub` for its grant) ends
   it.

What holds as before: the hub's machine is private and isolated, its
own key is `org`-kind and fenced off it (checked by aura-api before the
hand-over and by the hub at every start, `hub_fence`), and it gets no
zID session, no service key and no `DATABASE_URL`
(`docs/cloud-isolation.md` D1, D3, D4, I1 to I9). What changed: aura-api
makes it in Aura's central account with its own key, so the desktop
needs no boxd key and never `Exec`s on `HUB1`. Members' switches,
`/cloud` for any other agent and a coordinator's `manage_members` move
as before.

Choices made (each can be changed):

- *No confirmation.* The flip is the request (the user's decision,
  2026-12-12). The offer, the second flip within 10 minutes and the
  review's survey are gone: in Aura's own account there are no other
  members of the user's or machines of theirs to name.
- *Making is driven by the desktop's polls*, because a Vercel Function
  stops when it answers and is limited to 30 s a request here. Each step
  is safe to run again, and a lease keeps two requests from running
  steps at once.
- *The hub runs the members' build* (C32), named by the desktop on each
  make. **Why the hub was a separate build before:** when making hubs
  moved to aura-api in one central account (C17), the hub's `org`-kind
  key reached every shared machine of the one org, other users'
  included, so aura-api ran only a build it chose itself. aura-api runs
  on Vercel and reaches no build provider, so the only build it could
  name was a GitHub release (`AURA_HUB_BUILD_URL`, the `hub-build`
  release), filled by a workflow agents' tokens couldn't install (I8).
  It was never published, so every make answered 503 "build isn't
  published yet". Nothing in the program needed a different build:
  the hub is `aura hub serve --cloud` from the same binary. What
  remains different is kept small: aura-api fetches only from a shared
  `build-provider` or `queue-runner` machine of the org whose domain it
  reads itself (422 `HUB_BUILD_REFUSED` otherwise), and it refuses a
  hub on a user's build while another user's hub runs in the org (409
  `CLOUD_ORG_SHARED`), the single-org limit of
  `docs/cloud-isolation.md` §4, until an org per user or label-scoped
  keys. The capability that opens the build goes on `Exec` stdin into a
  root-only file the setup job removes, and is never stored.
- *The coordinator still moves through the desktop's own placement*,
  which places it with the desktop's boxd setup as for any member.
  Carrying the channel to the cloud hub, so the hub places it, is P9.
- *aura-api unreachable at the flip keeps the coordinator here*, saying
  so, rather than moving it without knowing about the hub.
- *Signed out with `AURA_CLOUD_REQUIRE_ZID=0`* (development only), the
  coordinator moves without the hub step, as before.
- *To retry a hub that wasn't made*, flip the coordinator back and to
  the cloud again, or run `aura cloud activate`.
- *Not built yet.* The channel's own state (history, todos, inbox, the
  queue) is still coordinated by the desktop's hub: carrying it to the
  cloud hub is P9's `aura cloud move`, and a desktop attaching to the
  cloud hub needs its door on `HUB1` and the desktop's discovery.
- *Key rotation (C28) and hub updates (C29) are aura-api's now*, since
  no desktop key reaches a hub in Aura's account. Any `POST
  /v1/hub/cloud` for a made hub refreshes it when due: a key over
  60 days old is rotated (the new key minted, fenced and handed over
  before the old one is deleted), and a build other than the one the
  hub runs is installed (then its checks, a new key, the grant and a
  restart; an installed build of that sha256 isn't downloaded again). A
  refresh is no new attempt, and one that stops leaves the hub running
  as it was, never destroyed. Every coordinator flip to the cloud asks,
  on its console, and `aura cloud activate` asks too, naming the build
  this computer adopted (its sidecar under `AURA_HOME/cloud`).
- *The hub follows the desktop that last flipped*: with two desktops on
  different builds, the hub runs the build of the last one to move a
  coordinator to the cloud.
- *Sleeping is a hibernation, never a destroy*, and only of a made hub
  nothing is being done to; a wake goes through `Running` and then only
  what is due (a new build, an old key), so a plain wake runs nothing
  on `HUB1`.

- **Afterwards the user can** make a channel on their cloud hub, with its
  coordinator and members each on a machine of their own, close the
  laptop, and find it carried on when they open it on another computer
  after signing in.
- **Tests**:
  - activation against the fake provider; the hub refuses a token for
    another user; a desktop refuses a domain not in its row; a hub
    restart keeps the session and refreshes it;
  - in cloud mode: a new channel's coordinator is placed before its first
    turn (fake provider); a member, a workflow run's agent and a subagent
    are placed; a failed placement leaves the agent waiting, and a
    counting fake shows the local runner never called;
  - `AURA_COORDINATOR_HOST=local`, `/local` for an agent and a `local/*`
    model are refused with the message; `UiCommand::Terminal` and a
    channel terminal are refused, and a TERMINAL line goes to the
    agent's machine;
  - no merge queue processor starts for any repo, even one with no
    runner, and `/local` and Stop on the queue are refused;
  - a clone holding a hook that would write a file leaves no file after
    the hub's fetch and `pack_project`;
  - the unit has `User=aura-hub`, the hardening lines and no
    `User=@USER@`; the install script makes the user and grants no sudo
    (no `sudo` group, no sudoers file);
  - a build with `local-shell` refuses `hub serve --cloud`; a hub
    `BuildKey` has no features;
  - activation refuses a hub not in cloud mode, running as a user with
    sudo, or reporting `local-shell`;
  - the hub opens named proxies only to member machines' gates, never to
    its own machine; a cloud hub build answers 404 on
    `/ws/preview/tcp/{port}` and `/ws/terminal`;
  - the fake provider learns private and shared machines and key kinds
    (an `org`-kind key's call on a private machine is refused as boxd
    refuses it). With it: `HUB1` is created isolated, not shared and
    labelled `aura.role=hub`; machines the hub places are shared;
    activation refuses a fleet key that reaches `HUB1` and a second hub
    machine for the install, and names the org's other members and the
    user's non-isolated machines; a hub whose key reaches its own
    machine refuses to start in cloud mode;
  - the hub never calls `Exec` or an upload on `HUB1` (a counting fake),
    including when a newer build appears: it only tells its clients, and
    a desktop's update does the `Exec` with its own key; the orphan
    sweep never destroys an `aura.role=hub` machine;
- **End to end**: activate, start a cloud channel, shut the laptop for an
  hour, sign in on a second computer: the channel's work and todos moved
  on. On `HUB1`, `sudo -n true` as `aura-hub` fails, `ps` shows no agent's
  process, and the HOST tab shows the coordinator and every member on
  machines of their own. `boxd` with the hub's `org`-kind key can't
  `exec` on `HUB1`; with the desktop's own key it can.

### P6b. Credentials move to the hub

The sealed handoff (§5), the hub as sole refresher of plan tokens and
minter of GitHub tokens, the device's "held by your cloud hub" state.
**Needs P6a's cloud-hub mode, coordinator placement, own user and build
rule on main.** The device repeats P6a's activation check before it seals
anything (§5, step 0). A hub whose vault holds handed credentials won't
open the vault outside cloud mode. The hub's boxd key is the
`org`-kind fleet key P6a minted for it, never the device's own (§5,
"Which boxd key reaches what"); P6b moves it from its key file into the
vault. Machines still get only their
host-bound tokens (`machine_env.rs`), never the fleet key, the GitHub App
key, the vault key or the store key.

Whether boxd lets an API key call `CreateApiKey` (for an `org`-kind
key) is checked live in P6a-3. If it does, the device mints the fleet
key with its own `BOXD_API_KEY`; if not, activation and rotation ask the
user to mint it in boxd's console and paste it (§5, "To ask boxd",
item 4).

- **Afterwards the user can** leave cloud members working on Claude or
  ChatGPT plans for days with the laptop off; GitHub pushes and C2
  integration calls keep working.
- **Tests**:
  - a bundle sealed to another key, or replayed with another hub id,
    doesn't open;
  - the device stops refreshing a handed token;
  - audit rows for each entry;
  - refresh on the hub rotates the machines' secrets;
  - the handoff is refused, with nothing sealed, to a hub not in cloud
    mode, one whose unit runs as a user with sudo, or one with a
    `local-shell` build;
  - a hub holding handed credentials refuses to open its vault when
    started without `--cloud`;
  - a placed agent's environment holds none of the handed keys;
  - the fleet key in the bundle is a new `org`-kind key with a 90-day
    expiry; the device's own key is never in the bundle;
  - with the private/shared-aware fake provider, every call the hub
    makes on `HUB1` with the fleet key is refused, and its calls on the
    shared fleet machines succeed;
  - shared machines without this install's `aura.install` label, and
    the org's other members, are listed, and nothing is minted until the
    user confirms;
  - rotation: with 30 days left an attaching desktop mints, hands over
    and, once the hub confirms, deletes the old key; a failed
    confirmation keeps the old key; the 14-day notice reaches every
    client; an expired key refuses new placements with the reason and
    stops no running machine;
  - `/cloud deactivate` deletes the fleet key.
- **End to end**: hand over, turn the laptop off for 6 hours, the members'
  plan turns still run and their pushes land. In boxd's console the hub's
  key shows as `aura-hub-<install>`, of kind `org`, with its expiry, and
  deleting it stops new placements at once.

### P7. The local git follower, and coordinators placed from a local hub

Coordinators on a cloud hub are placed from P6a, with no setting. P7
gives the same choice to a desktop's own local hub:
`AURA_COORDINATOR_HOST`, either `cloud` (the default once the user has a
cloud hub) or `local`. A cloud hub refuses `local` (P6a). The local git
agent becomes an optional checkout follower in the desktop
(`AURA_LOCAL_GIT=on|off`, default off with a cloud hub). It fetches
landed commits into the user's checkout when the desktop runs, and never
runs on a cloud hub.

- **Afterwards the user can** start a channel from a local hub whose
  coordinator and members are all cloud agents, and keep their own
  checkout up to date with what landed while the laptop was closed.
- **Tests**: on a local hub, a new channel's coordinator is placed with
  `cloud` and runs here with `local`; the follower fast-forwards and
  recovers as `local-git.md` describes, from the desktop; a cloud hub
  starts no follower and refuses `AURA_COORDINATOR_HOST=local`.
- **End to end**: new channel, laptop closed, the coordinator assigns,
  members ship, the queue lands; reopen: the follower brings main up to
  date.

### P8. The merge queue is cloud-only

merge-queue-roadmap.md §2.3 and §2.4: for a repo with a runner the app
keeps no `MergeQueue` or processor, only a read-only view of the runner's
page; actions (requeue, cancel, hold, clear) are calls to the runner. No
hand-back: the takeover gate, `FALLBACK_MISSES`, `hand_back`,
`CLOUD_AGAIN_AFTER` and the node's `/v1/queue/handoff` and `/release`
routes go. A broken runner is replaced by a fresh runner machine. The
agents' queue notices are made from the runner's page. A repo without
GitHub or a boxd key keeps the local queue as today.

**As built (P8a).** Nothing automatic lands a runner's repo on the laptop
any more:

- *The supervisor never hands back* (`aura-app`
  `factory/runner/supervisor.rs`). A runner in trouble is recycled twice
  as before. After that its machine is **replaced**: destroyed, gone from
  boxd, and made again from the base snapshot under the same name
  (`CloudHub::replace_queue_runner`, `hub/queue_runner/replace.rs`). The
  fresh runner is the same lease owner (`runner:<name>`), so it takes its
  own lease back at once. A replacement happens at most once every
  `REPLACE_EVERY` (1 h). `Action::HandBack`, `CLOUD_AGAIN_AFTER`,
  `may_return`, `keep_hand_back`, `runner_kept_lease` and the ladder's
  `handed_back_at`/`handed_back_why` are gone. A ladder file saved by an
  older build that says the queue was handed back still reads. The old
  fields are ignored, and the queue goes back to the runner.
- *The link has no fallback* (`runner/link.rs`). `FALLBACK_MISSES` and
  `RunnerLink::without_fallback` are gone. A missed poll answers
  `Unreachable { misses }` however many polls miss, and it never opens
  the gate. `LinkState::Fallback` and `RunnerState::Fallback` are now
  `HandingBack`. That state only occurs when the user asks for the cloud
  again after landing here, while the hub finishes its run and hands the
  lease back.
- *No processor while the runner owns the queue* (`factory/service/stop.rs`,
  `factory/runner/local.rs`). The QUEUE tab's feed and the watcher start
  for every repo. The processor starts at once only for a repo with no
  runner hook: no GitHub, no boxd key, or `AURA_QUEUE_RUNNER` off. That
  repo keeps the local queue exactly as before. A runner's repo gets its
  processor the first time the gate opens, and only then. Once started it
  stays for the rest of the run, with the gate shut again after a return
  to the cloud, so it lands nothing.

Decisions, each changeable:

- *The user's explicit local mode stays* (roadmap §2.4, "local landing
  is a mode"). The HOST tab's Stop, `/cloud stop-runner`, `/local` and a
  saved local choice still land merges on this computer, behind the
  lease. They are the escape hatch of [cloud-outages.md](cloud-outages.md),
  and the user chooses them. The doc above said every route that serves
  them goes. That would remove the only way to land during a boxd
  outage, so it was the unsafe reading. **On a cloud hub this mode is
  refused** (P6a): landing runs a project's tests, which never run next
  to the hub's keys. There the escape hatch is `aura cloud move --back`
  and then `/local` on the laptop's hub.
- *So `/v1/queue/handoff`, `/v1/queue/release` and
  `/v1/queue/release-if-drained` stay on the node*, and the link's
  `hand_back` stays too. The switch back to the cloud needs the handoff.
  Without it, the runner's branch intake would queue again the heads the
  hub cancelled or failed while it landed. Nothing automatic calls these
  routes now.
- *The takeover gate stays*, as the fence of that mode. Only a user
  action opens it.
- *A replacement needs proof that the runner stopped.* It destroys a
  disk (the warm cache and the run logs), so the lease read from GitHub
  must show expired or missing. A lease that can't be read proves
  nothing, because a laptop that lost its network sees the same thing,
  and neither does any live lease. Without that proof, merges wait, and
  the ladder starts over once an hour has passed since its last recycle.
- *Nothing waiting is lost with the replaced disk.* The hub's queue keeps
  every push and sends it again, the new runner's branch intake finds
  every `aura/*` head, and it numbers entries past every id on main.
- *The runner still starts without zID* (P3). It is now the queue's only
  owner, so gating it on a sign-in would stop landing over a sign-in.
- *The read-only view is the mirrored queue file for now.* The app's
  `MergeQueue` stays as the store that the QUEUE tab, the agents'
  notices and the overlap warnings read, with no processor on it. A
  page-only view that deletes `state/mirror.rs`, `state/import.rs`,
  `processor/landed.rs` and their tests (roadmap §2.3) is **P8b**. It
  changes what every one of those readers reads, so it lands on its own.

- **Afterwards the user can** trust that nothing they do on the laptop
  (closing it, a crash, a stale lease, a runner that stops answering)
  changes what the queue lands. Only their own `/local` or Stop does.
- **Tests**: the supervisor recycles twice and then replaces, never hands
  back, waits out the hour between replacements, never replaces on an
  unreadable or live lease, and forgets an old ladder's hand-back
  (`supervisor/tests.rs`). The fake provider shows a replaced runner's
  machine destroyed and a new one made under its name
  (`hub/tests/queue_runner.rs`). An unreachable runner keeps merges
  waiting for fifty polls with the gate shut, and its push reaches it on
  return (`tests/it/runner_view.rs`). The hub never takes an expired
  runner lease until the user lands here, and the queue goes back on the
  user's return to the cloud (`runner_link.rs`, `runner_hold.rs`). The
  agents' notices are made from a fixture runner page, each finish once
  (`runner_view.rs`). A view-only repo starts no processor until the user
  lands here, then exactly one, and a repo saved local starts one at once
  (`factory/runner/tests.rs`). A repo with no runner lands as before (the
  merge queue's own suite and `factory_restart`).
- **End to end** (user-run follow-up): queue three entries, quit the app:
  all three land, and on reopening the QUEUE tab and the agents' notices
  show them landed. Then `kill -STOP` the runner's node with work queued.
  The runner is recycled twice, then replaced, and the HOST row never
  says the hub lands.

### P9. Existing state moves to the hub

`aura cloud move` (with a plan step that writes nothing, as
`aura db import` does):

1. `aura db verify`; refuse on anything unclean.
2. Upload, resumably and while the app keeps working, the stores the hub
   needs that Postgres lacks: the non-record families of `D/db` as a
   sealed RocksDB checkpoint, `inbox-owed.json`, `sessions/`,
   `checkpoints/`, `AURA_HOME/cloud`, agent definitions and skills.
   About 0.8 GB plus whatever of `D/db` isn't records; traces stay local.
3. The hub takes each agent's record from Postgres, opened with the
   handed store key.
4. The switch: running turns finish or pause, each agent's writer lease
   goes to the hub, a last delta is sent, the hub claims the running
   machines by name with its fleet key (the device first shares each
   with the org, `ShareVm`, since the hub's `org`-kind key reaches only
   shared machines; none is replaced), and the `hubs` row turns `cloud`.
   Every agent that ran on the laptop, coordinators included, is placed
   on a machine at the switch, because the cloud hub runs none itself
   (P6a). An agent whose placement fails waits with the reason and stays
   runnable after `--back`. Turns pause for minutes, not hours.
5. Local data is kept (D10). `aura cloud move --back` is the same in
   reverse.

- **Afterwards the user can** take their existing channels, members and
  history to the cloud and close the laptop.
- **Tests**: an interrupted upload resumes; a record mismatch stops the
  move before the switch; the hub claims running fake machines; every
  local agent and coordinator is placed at the switch and none runs in
  the hub; `--back` leaves the laptop's store as the truth again.
- **End to end**: move a live channel with members working; their turns
  resume on the cloud hub; `--back` and forth once more.

### P10. Webhooks and supervision in the cloud

Webhooks are served on the hub's domain (`POST /v1/workflows/hooks/{id}`
behind boxd's proxy, the existing per-hook secrets, size and rate limits),
so they fire from the internet. They are the only route on the hub's
domain that answers without a zID token. A run a webhook starts places
its agents as every run does (P6a), and no preview or shell route is
added. Systemd is the hub's supervisor; the
`supervisor` programmed agent (`SUP1`) reads the unit's state, restarts
and watchdog kills; the desktop's supervisor stays for a local hub.

- **Afterwards the user can** fire a workflow from GitHub or any service
  with the laptop off, and see in the panel when the hub was restarted.
- **Tests**: webhook auth, limits and unknown hooks on the hub; a run a
  webhook fires places its agent and runs nothing in the hub; with no
  zID token, every path other than a hook answers 401 or 404; SUP1
  parses the unit's states and restart counts.
- **End to end**: a webhook from `curl` on another machine starts a run;
  `kill -9` the hub, systemd restarts it, SUP1 says so.

### P11. The phone reads the hub

The phone attaches to the hub's projection over WSS (§6) with the wider
set of actions.

- **Afterwards the user can** run their swarm from the phone with every
  computer off.
- **Tests**: the app's tests against a stub hub; each new action round
  trips; asking a cloud hub to run a member locally or open a shell is
  refused with P6a's message; the relay still works for a local hub.
- **End to end**: laptop off, from the phone: start a channel, send a
  task, approve a call, read the queue.

### P12. A web client

`aura-mobile` on wasm at `app.aura.ai` (§6).

- **Afterwards the user can** use Aura from any browser.
- **Tests**: the wasm build in CI; the app's tests on the wasm target
  where they run; offscreen screenshots.
- **End to end**: sign in at `app.aura.ai` on a computer that never had
  Aura, open a channel, send a message.

### P13. Hardening

- **Several driving desktops**, each with its own views.
- **A wrapped store key**: the hub's key file is wrapped by a key aura-api
  releases only to the hub's token (its grant), so a copy of the disk alone
  doesn't open the store.
- **Daily backups of the hub's disk**, on boxd's own schedule
  (`SetBackupSchedule`), set on `HUB1` by a desktop with its own key;
  `HUB1` is private, so the fleet key can neither take nor delete them; snapshots taken by
  a desktop where the cluster has no backup store. Then a restore drill:
  a new hub from the latest backup, then the records from Postgres,
  checked with `aura db verify`.
- **Hub builds vouched for outside the fleet.** A desktop installs on
  `HUB1` only a build whose digest something the fleet key can't reach
  vouches for (a commit build's GitHub Actions attestation, or the
  desktop's own build of the same key), so a build planted on `BLD1`
  with a stolen fleet key never reaches the hub (§5, "What is left").
- **Narrower boxd keys** as boxd offers them (§5, "To ask boxd"), and an
  egress allowlist on `HUB1` once C2's hosts are listed.
- **Per-org Postgres roles** (postgres-migration.md Phase 7) before a
  second org.

## 9. Cost

boxd list rates (`PriceRates::boxd_list`: €0.039 per active vCPU-hour,
€0.012 per GiB-hour of memory in use, €0.00008 per GiB-hour of disk).

| Machine | Estimate |
|---|---|
| Cloud hub, `S2x8`, always awake | about €30 to €60 a month |
| Build provider, hibernated | about €2 to €4 a month |
| Build provider, building on `S8x32` | about €0.45 to €0.55 an hour: about €15 to €30 a month at an hour a day |
| Coordinator machines | what members cost today, hibernating when idle |
| Merge queue runner | unchanged (merge-queue-runner.md §8) |

## 10. Risks

- **Secrets on a cloud machine.** The hub's boxd key, the GitHub App key
  and plan tokens leave the device. Mitigations:
  - cloud-hub mode: the hub runs no agent, coordinators included, and no
    typed command, and it lands nothing itself;
  - it runs as `aura-hub` without sudo, under systemd's sandboxing;
  - its build never has `local-shell`, and it serves no preview links;
  - `HUB1` is private and isolated in the org the fleet uses; the boxd
    key the hub holds is an `org`-kind key minted for it, which reaches
    only the org's shared machines, expires after 90 days and can't
    reach `HUB1` (§5, "Which boxd key reaches what");
  - it holds no internal or service key to aura-api or the database
    (C31);
  - the device checks all of this before handing anything over (P6a,
    P6b);
  - everything is sealed in its vault, nothing is in its environment,
    and every handoff is audited;
  - P13 wraps the key.

  What is left: a stolen fleet key is root on every shared machine of
  the org and can plant a build on `BLD1` (P13 closes that), and a
  stolen desktop reaches the hub. The fence between the fleet key and
  `HUB1` is boxd's private/shared line, not an org, so it rests on boxd
  keeping `org`-kind keys off private machines: checked live at every
  activation and handoff, and asked of boxd in writing (§5, "To ask
  boxd").
- **A single point of failure.** A hub that is down stops coordination.
  Mitigations: systemd with a watchdog, boxd's persistent disk, daily
  backups, restore from Postgres, and `aura cloud move --back`.
- **Plan terms.** Claude Pro/Max and ChatGPT plans are meant for one
  person's interactive use; running them from a cloud hub doesn't change
  that (configuration.md, "Cloud agents").
- **The UI wire is large.** About 200 variants; landed in groups, with
  unconverted variants dropped and counted rather than breaking a client.
- **Two refreshers.** A device that keeps refreshing a handed token would
  revoke the hub's. The handoff marks the token as held by the hub and the
  device's refresher skips it; a test pins that.
- **zID outages.** A client can't attach while zauth is down; the hub keeps
  working (it checks tokens against cached JWKS keys).

## 11. Rollback

- Builds have no rollback setting: a machine that can't fetch the
  cloud build gets the per-machine upload on its own.
- `AURA_COORDINATOR_HOST=local` places new coordinators on the laptop,
  from a local hub only. A cloud hub has no such rollback: it places
  every agent, and `aura cloud move --back` is the way back.
- `aura cloud move --back` returns every channel and lease to the laptop
  hub; local data is kept by the move, so nothing is lost.
- `/cloud deactivate` stops `HUB1`, revokes its grant and deletes
  its fleet key, keeping its disk until the user deletes it; after
  `--back` it ends the hub's cost.
- For the merge queue, a repo without a runner keeps the local queue
  (P8). For a repo with one, `/local` or the runner's Stop lands merges
  on this computer by the user's choice, behind the lease.

## 12. Decisions

Each taken as the safe, conventional option; each can be changed.

| # | Decision |
|---|---|
| C1 | Builds come from the cloud, through a build provider machine of its own; RUS810's upload stays as the last fallback, with no setting to pick it |
| C2 | Smallest first step: one push into the runner's existing cache (P1), before the provider exists |
| C3 | The cloud hub keeps its own RocksDB store; Postgres is the copy and the restore path, not the live truth, for now |
| C4 | The hub runs no agent tools and no typed commands: in cloud-hub mode (P6a) it places every agent, coordinators included, on a machine of its own, runs no terminal and lands nothing itself. This lands before any key moves to the hub (P6b) |
| C5 | One cloud hub per user, `S2x8`, always awake |
| C6 | zID is required for every cloud function; `AURA_CLOUD_REQUIRE_ZID=0` only for development and tests |
| C7 | The hub checks zID tokens itself with `aura-zauth` and admits only its owner; it holds no zID session of its own, only a hub grant and its own key (`docs/cloud-isolation.md` D4) |
| C8 | aura-api holds where the hub is (`hubs`), never its keys or tokens |
| C9 | Credentials move once in a sealed bundle; the hub becomes the only refresher |
| C10 | The `gh` login isn't moved; the GitHub App covers the hub and the runner |
| C11 | The UI wire is JSON over WSS, versioned, with replay; one driving desktop until P13 |
| C12 | The merge queue for a repo with a runner never lands on the laptop on its own; local landing stays a mode for other repos and the user's explicit `/local` or Stop (P8a) |
| C13 | Webhooks go public only on the cloud hub's domain, with the existing secrets and limits |
| C14 | The local git agent becomes an optional desktop follower, off by default with a cloud hub |
| C15 | Local data is kept after the move; `--back` reverses it |
| C16 | The web client is the phone app on wasm, at `app.aura.ai`, with a TypeScript client as the fallback |
| C17 | *Superseded 2026-12-12 (the user's decision).* Every cloud hub is made by aura-api in **one central boxd account**, with aura-api's own `BOXD_API_KEY` (a Vercel production variable): never a boxd account, org or key per hub or per user. One org in that account for now; users sharing it is a known limit (`docs/cloud-isolation.md` §4) until an org per user or label-scoped keys (I10). Was: machines run in the user's own boxd account, an Aura-run hub billed through zpay later |
| C18 | Clients send zauth access tokens straight to the hub: no device tokens of our own |
| C19 | Projects without a GitHub remote, `local/*` (Ollama) models and the local git agent stay on a device |
| C20 | The phone reads the hub directly; aura-api's relay stays for local hubs |
| C21 | The hub is `S2x8` with a 50 GiB disk |
| C22 | Builds always come from the cloud, with the per-machine upload as the fallback; `AURA_BUILD_SOURCE` is removed. `AURA_COORDINATOR_HOST` (P7) defaults to `cloud`, `local` its rollback |
| C23 | Requests to the build provider, like pushes, are files written into its cache through boxd's file calls; its node is the only writer, so no route or credential exists for asking (P2a) |
| C24 | The cloud hub runs as the system user `aura-hub`, with no sudo, no capabilities and systemd's sandboxing; the login user keeps sudo for boxd `Exec` only, which only the user's own `member` keys reach, the desktops' (P6a, C27) |
| C25 | Cloud hub builds never have `local-shell`: `hub serve --cloud` refuses such a build, and activation and updates check for it (P6a) |
| C26 | Preview links are dropped from the hub: they stay on agents' machines behind per-link tokens, and the hub only opens and closes their boxd proxies. Rejected: a preview route on the hub's domain with a per-link secret and a port allowlist, which would put an internet-facing proxy without zID next to the keys for no gain, since no app runs on the hub (P6a) |
| C27 | (Under C17's change, "the org Aura already uses" is the central account's org and the desktop's key is aura-api's.) The user's decision: no boxd org of the hub's own. `HUB1` runs in the org Aura already uses, next to the fleet, private (not shared), isolated and labelled `aura.role=hub`, made with the desktop's own `BOXD_API_KEY`; there is no `BOXD_HUB_ORG` or `BOXD_HUB_API_KEY`. No key the hub holds reaches `HUB1`, through boxd's private/shared line (C28). Rejected: a hub org (the earlier design), one key for everything, a second boxd account (§5, P6a) |
| C28 | *Suspended 2026-12-13 by C34: hubs are made without a boxd key of their own.* The hub's boxd key is an `org`-kind key minted for it, which reaches only the org's shared machines; every machine the hub places is shared. 90-day expiry, rotated at 30 days left (by aura-api since C17 changed; by a desktop before), deleted by `/cloud deactivate`; the device's own key never leaves it. P6a hands it over as a `0600` key file; P6b moves it into the vault. A `member` fleet key, which would reach `HUB1`, only by the user's explicit choice (P6a, P6b) |
| C29 | The hub never updates or repairs itself: a desktop does, through boxd `Exec` with its own key. Rejected: a root updater on `HUB1` the hub triggers (§3, P6a) |
| C30 | boxd keys go no finer than an org plus the private/shared line, so that line, the expiry and revocation are the limit until boxd offers keys limited by machine, label, source or call; we ask boxd for those, and for a written promise that `org`-kind keys never reach private machines (§5, §13) |
| C31 | A cloud hub never holds an internal or service key to aura-api or the database: everything it sends aura-api goes with a hub token issued for its owner, scoped to that user and bound to the hub's key (`docs/cloud-isolation.md` D1, D3). The `DATABASE_URL` hand-over planned before is dropped (§4, §5) |
| C32 | The cloud hub runs the same build as the members: the desktop names its cloud build's record on each `POST /v1/hub/cloud`, and `HUB1` fetches it from the org's build provider or runner, as members do. No hub-build release, workflow or publish step. aura-api fetches only from a `build-provider` or `queue-runner` its boxd account owns (C33; it was "shared in the org") and refuses a hub on a user's build while another user's hub runs there (409 `CLOUD_ORG_SHARED`), until an org per user or label-scoped keys. The last coordinator flipped home puts the hub to sleep; the next flip to the cloud wakes it. Rejected: CI or the merge queue publishing a separate hub build (a second artifact, and a workflow agents can't install) (P6a, "The switch") |
| C33 | 2026-12-13 (coordinator, following RUS912's live run). aura-api's `BOXD_API_KEY` is a `member` key of the boxd account whose desktop holds the builds: the boxd key in Aura's integrations that members are spawned with. aura-api accepts a build only from a holder that key sees **private** and labelled `aura.role=build-provider` or `queue-runner`: boxd shows a private machine only to its owner (an org admin sees a billing line, never the machine), so seeing it private proves the account owns it. A shared holder is refused, because `GetVm` names no owner and a shared machine may be any org member's; a holder the key can't see is refused as another account's. The build's identity is checked as before (plain values, the holder's domain read from boxd, sha256 on the hub's machine). Hub machines are private to that same account, so its desktops reach them (C24, C29), and a second user's hub stays refused (409 `CLOUD_ORG_SHARED`) until an account or org per user. Rejected: the desktop sharing its build provider with the org (boxd `ShareVm`), which would put it in reach of every `org`-kind key there |
| C34 | 2026-12-13 (coordinator). A cloud hub is made **without a boxd key of its own**, because boxd refuses `CreateApiKey` to every API key and aura-api holds only one. The make's `key` step now only writes the hub's `machine` file; nothing is minted, fenced, rotated or deleted, and aura-api's boxd client has no key calls. Today's hub places no machines, so this costs nothing yet. Where a hub would need a key (placing a machine) it fails with a message saying it has none and why (`NO_HUB_KEY`), and it logs the same at start. The user rules stand: the hub holds no internal or service key to aura-api or the database, and everything it sends aura-api carries its owner's own token through the hub grant (C31). A key comes back (C28) once boxd lets an API key mint one |

## 13. What only the user can do

- Approve the spend: about €30 to €60 a month for the hub, about €20 to
  €35 for the build provider, and boxd quota for two more machines.
  (Approved for the hub, 2026-12.)
- Sign in with zID on the desktop at activation (it makes the hub's
  grant; no second password entry, `docs/cloud-isolation.md` D4), and
  agree to give the hub a
  boxd key of its own for the fleet and to move the GitHub App key, plan
  sign-ins and integration secrets to it. (Moving stored secrets
  approved, 2026-12.)
- ~~No boxd org to make; activation with the desktop's own key.~~
  Superseded (C17): every hub is made by aura-api in one central boxd
  account. Set `BOXD_API_KEY` in the Vercel project "aura prod",
  Production (Sensitive). (Set, 2026-12-12; under C33 it must be a
  `member` key of the boxd account whose desktop holds the builds, the
  boxd key in Aura's integrations, and is to be replaced with that key:
  see "Swap aura-api's boxd key" below.) Optional there: `BOXD_ORG`,
  `BOXD_BASE_URL`. No hub build to publish: the hub runs the members'
  build (C32). Only `hub-build.yml` was removed from
  `.github/ci-workflows/`; `scripts/install-ci-workflows.sh` stays for
  the other workflows, `ios-testflight.yml` included
  (`docs/ios-device-testing.md`), until installing workflows needs no
  terminal.
- For the live run, flip a channel coordinator's switch to the cloud from
  a desktop signed in with zID (or run `aura cloud activate`). It shows
  whether boxd lets the central key mint an `org`-kind key and whether
  an isolated `HUB1` can fetch the members' build from the provider.
  **Run 2026-12-13 (RUS912), on main at `9e739be61`**, from a desktop
  hub signed in with a throwaway wallet zID. The flip itself works: the
  coordinator moved to its own machine in 27 s (build source `runner
  cache`) and came back home in 2 s. The "Making your cloud hub" console
  named the build (`aura cbcf49a2bc37de80, the build your members run`)
  and then stopped at aura-api's first check: 422 `HUB_BUILD_REFUSED`,
  because aura-api's key gets "permission denied" on `GetVm` of the
  desktop's runner. Nothing was made. Flipping home then asked aura-api
  to sleep a hub that doesn't exist (404). Two things block every hub
  until they are decided:
  1. **The build holder is out of aura-api's reach.** A desktop makes
     its build provider and runners private (`shared=false`, as every
     machine of the user's install is today), and aura-api takes a build
     only from a holder it finds shared in the org (C32). Either the
     desktop shares its build provider with the org (boxd `ShareVm`,
     which also puts it in reach of every `org`-kind key there), or
     aura-api's `BOXD_API_KEY` becomes a member key of the user whose
     desktop holds the builds and aura-api accepts that user's private
     holders.
  2. **boxd refuses `CreateApiKey` from any API key** ("this operation
     requires an interactive session (`boxd login`) — API keys are
     fenced to one org and cannot manage the account"; checked live with
     a `member` key). aura-api holds only an API key, so it can't mint
     the hub's `org`-kind key (C28). The `give_key` step now names this
     instead of a bare "permission denied". Either boxd allows it, or
     the hub is made without a key of its own, which costs nothing while
     P6a's hub places no machine.
  Point 2 of the live check (an `org`-kind key can't reach `HUB1`) needs
  such a key, and boxd mints one only from an interactive session, which
  no agent has.
  **Decided 2026-12-13:** point 1 by C33 (aura-api's key becomes the
  build-holding account's `member` key and accepts that account's private
  holders), point 2 by C34 (the hub is made without a boxd key of its
  own). Both landed in aura-api; the flip then needs only the key swap
  below.
- **Swap aura-api's boxd key (C33).** Agents' machines hold no Vercel token. In the
  Vercel dashboard, project "aura prod", Settings, Environment Variables:
  edit `BOXD_API_KEY` for Production, paste the boxd key from Aura's
  Integrations panel (the `member` key members are spawned with), keep it
  Sensitive, save, then redeploy the latest Production deployment
  (Deployments, the top one, Redeploy) so the function reads it. Leave
  `BOXD_ORG` unset unless that key's default org isn't the one its
  desktop uses. Then flip a coordinator to the cloud: the "Making your
  cloud hub" console should pass the build check and make the machine.
- ~~Open Aura on a desktop now and then to renew the hub's key and apply
  updates.~~ aura-api rotates the key and installs newer builds when a
  desktop moves a coordinator to the cloud or `aura cloud activate`
  runs; flipping a coordinator to the cloud once every two months is
  enough to keep the key current.
- Ask boxd for keys limited by machine label, keys bound to a source
  machine, keys limited in calls or `Exec` user, `CreateApiKey` from an
  API key, a per-key call log, and a written promise that an `org`-kind
  key never reaches a private machine (§5, "To ask boxd").
- Choose when to run `aura cloud move`: turns pause briefly at the switch.
- ~~Deploy aura-api with the `hubs` routes.~~ Done: the live aura-api
  serves `/v1/hub` (hubs are `keyed_rows` table code 52, so there is no
  migration) and needs no new environment variable.
- Ask the zID team whether zauth can issue machine keys for a service.
- Set up DNS for `app.aura.ai` before P12.
- Ship the phone app through their Apple account (TestFlight) for P11.
- Set the P13 key-wrapping secret in aura-api's Vercel project.
- Run, or give an agent a boxd key for, each phase's live end-to-end
  check on boxd and the phone. The agents' machines hold no boxd key
  (`machine_env.rs`), so these are recorded as follow-ups rather than
  waited on.
