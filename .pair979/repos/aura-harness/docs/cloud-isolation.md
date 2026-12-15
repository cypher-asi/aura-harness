# Cloud isolation: hubs, members and aura-api/db

Status: **I1 to I9 built**; section 10 says how, and what is
left (I1's RLS refusal, the runner's token expiry, deploying the
gateway's side of I7). It answers one question: how aura-api and
its database are kept apart from each hub (the coordinator that connects
a user's agents), and how each hub and each member is kept apart from
the others, when each runs on an isolated boxd machine.

It is checked against the code on main as of this writing, not against
the plan. It builds on [aura-in-the-cloud.md](aura-in-the-cloud.md),
"the plan" below, and doesn't change it. Section 9 lists the isolation
steps (I1 to I10) and where each fits among the plan's phases. Paths are
under `repos/aura-harness/crates/` unless they start with `repos/`.

Inputs taken as given:

- aura-api runs on Vercel at `https://api.aura.ai`. It checks ZID (zauth)
  access tokens itself and is the only holder of the Neon credential.
- Hubs register with it under `/v1/hub`, stored in `keyed_rows` with
  table code 52.
- In P6a a cloud hub runs no agent, and its coordinator is placed on a
  machine of its own, as members are.
- C2 integration calls run through the hub's vault.
- P13 plans a key-wrapping secret held by aura-api.
- **All of a user's machines share one boxd org.** The user decided
  this, and it replaces the plan's separate hub org (C27).
- **No hub or coordinator holds an internal or service key to aura-api
  or the database.** This is the user's rule, recorded as decision D1
  below.

## 1. The answer in short

- **The boundary.** Hubs and members never reach the database. aura-api
  is the database's only client.
  - A hub reaches aura-api only with a **hub token**: issued to its user,
    bound to the hub's id and to a key pair the hub made itself, limited
    to the hub's routes, valid for 15 minutes, and revocable from any of
    the user's devices.
  - A member reaches neither aura-api nor the database, nor any other
    member. It talks only to its own hub, over a socket the hub opens.
- **The unit** is one hub per user per org, which is what the `hubs` row
  already keys. There is no hub per channel. Channels are kept apart
  inside a hub, and each agent runs on a machine of its own.
- **Offline operation.** The hub keeps working while the user is away by
  exchanging a signed assertion for a new hub token. It holds no ZID
  refresh token. So it needs no second ZID sign-in and no zauth machine
  key.
- **The worst cases.**
  - A stolen member is one agent's machine. It can use the repository
    token and plan tokens of that machine, not read them.
  - A stolen hub is everything of one user: their vault, plan tokens,
    GitHub App key and boxd key. It is never the database, never another
    user, and never the user's devices or Notes.
- **The top gaps today**, all closed by section 9:
  1. The hub's Postgres copy connects straight to Neon with the one
     shared `DATABASE_URL`.
  2. Members receive the user's full ZID access token on every turn.
  3. aura-api can't tell a hub from a device. Any token can replace a
     live `hubs` row by echoing its `session_id`.
  4. Members share one mesh token per project and can mail each other
     over their public domains.
  5. The node token opens every route of a node and never expires.
  6. The merge queue runner runs agent-written checks outside the build
     jail, next to its GitHub credential.

## 2. Trust zones

| Zone | What runs there | What it holds | Trusted by |
|---|---|---|---|
| **Z0 aura-api and aura-db** | aura-api on Vercel, Neon Postgres | `DATABASE_URL` (one shared role), the Resend and Blob keys, the central boxd account's `BOXD_API_KEY` (every cloud hub is made with it, C17); from I2, the hub-token signing key and the P13 wrapping secret | Everyone, as the source of truth for who owns which rows |
| **Z1 zauth** (external) | ZID sign-in | The users' identities and sessions | Everyone, as the root of identity |
| **Z2 a user's devices** | Desktop, phone, web | Their own ZID session; the desktop also holds `BOXD_API_KEY` (only for placing agents from its own hub; never needed to make the cloud hub) and, until P6b, the plan sign-ins, a self-hosted GitHub App's key (Aura's own App key stays in aura-api), the vault key and the store key | The user |
| **Z3 a hub** (one per user per org) | `aura hub serve` on `HUB1`: channels, mesh, placements, vault, schedules, C2 calls, the hub's RocksDB | From P6b: the vault (integration secrets), plan refresh tokens, a self-hosted GitHub App's key if any (Aura's App mints through aura-api, `hub:github`), a boxd key for the org, the store key; from I3: its hub key pair and grant | Its user's devices, over the ZID-checked door |
| **Z4 a member** (one per agent, coordinators included) | `aura-node` running one agent's turns and tools, as the login user, who has sudo | A node token (inbound), host-bound boxd secret *placeholders* for plan tokens and the repository's GitHub token, its clone | The hub, for that agent only |
| **Z5 the build provider** (`BLD1`) | Cloud builds in the `aura-build` jail | A read-only GitHub token (placeholder), the attest key, the build cache | The hub (attested records only), members (only through the sha256 the hub sends) |
| **Z6 the merge queue runner** (`MRU1`) | The queue: intake, checks, landing | The repository's GitHub write token (placeholder) | The hub, over the node token |
| **Z7 boxd and GitHub** (external) | The machine control plane, egress proxy and secrets; repositories | The real values behind every placeholder | Everyone, as infrastructure |

A **coordinator** is a member (Z4) with a coordinator's role. After P6a
it holds no more than any member. Its power is what the hub lets it
say: assignments go out as mail through the hub, which checks them.

```mermaid
flowchart LR
  subgraph Z2[Z2 devices]
    D[desktop / phone / web]
  end
  subgraph Z0[Z0 aura-api + Neon]
    API[aura-api]
    DB[(Neon)]
  end
  ZA[Z1 zauth]
  subgraph ORG["one boxd org (the user's)"]
    HUB[Z3 HUB1]
    M1[Z4 member]
    M2[Z4 coordinator]
    BLD[Z5 BLD1]
    MRU[Z6 MRU1]
  end
  GH[Z7 GitHub]
  D -- "ZID token" --> API
  D -- "ZID token, WSS door" --> HUB
  D -. "boxd key: Exec for activation, updates" .-> HUB
  HUB -- "hub token + DPoP proof (I2)" --> API
  API -- "only client" --> DB
  HUB -- "node token, WSS it dials" --> M1
  HUB -- "node token" --> M2
  HUB -- "boxd file calls" --> BLD
  HUB -- "node token, /v1/queue" --> MRU
  M1 -- "per-build capability, GET only" --> BLD
  M1 -. "placeholder via boxd egress" .-> GH
  MRU -. "placeholder via boxd egress" .-> GH
  HUB -. "JWKS only" .-> ZA
```

Every arrow not drawn is refused by design. That includes member to
member, member to aura-api, member to the hub's door, hub to Neon, and
anything to another user's hub.

## 3. Who may reach whom

| From → to | Who dials | Credential | Scope | Lifetime | Today |
|---|---|---|---|---|---|
| Device → aura-api | device | ZID access token | Every route, the caller's rows | 15 min; introspected, cached 60 s | As designed |
| Device → hub door | device | ZID access token, sent on the socket | Owner only (`sub` = the hub's user) | Rechecked every 60 s | As designed (`surface/aura-app/src/hub_serve/zid_door.rs:55-67`, `door.rs:145-180`) |
| Device → aura-api `/v1/hub/cloud` | device | ZID access token, fresh sign-in | Making and destroying the caller's own hub | 15 min | Built: the switch and `aura cloud activate` |
| aura-api → `HUB1` | aura-api | The central account's `BOXD_API_KEY` (a Vercel production variable), through `Exec` | Making the hub: build, unit, checks, key and machine name on stdin, grant | Key until revoked; one-hour JWTs | Built (`repos/aura-api` `cloud_hubs`). No device reaches `HUB1` any more |
| **Hub → aura-api** | hub | **Hub token + DPoP proof** (I2) | Its own `hubs` row, heartbeat, the record copy, the P13 key release | 15 min; grant 90 days; revoked within 60 s | No client yet (`/v1/hub` calls: not found). The plan has the hub use its own ZID session |
| **Hub → Neon** | never | none | none | none | **Direct, with the shared `DATABASE_URL`** (`surface/aura-app/src/db_shadow/mod.rs:48-52`, `:168`) |
| Hub → zauth | hub | none | `GET /.well-known/jwks.json`, to check clients | n/a | As designed |
| Hub → member | hub | Node token, one per machine, on `WSS /v1/mesh` | Should be: that agent's routes | Should be: 24 h, then re-claimed | Opens **every** node route, no expiry (`surface/aura-node/src/gateway/auth_mw.rs:45-62`, `cloud_node/mod.rs:330-337`, `engine/aura-engine-cloud/src/fleet/mod.rs:377-382`) |
| Member → hub | n/a (frames on the hub's socket) | The link itself | Frames as its own agent: mail, C2 calls, record hints, previews, stats | The link | Sender checks exist, but an unknown sender id passes (`engine/aura-engine-cloud/src/hub/links/sender.rs:26-47`) |
| **Member → member** | never | none | none | none | **Shared mesh token per (owner, project)** on `/v1/mesh/mail`, over public domains (`fleet/mod.rs:415-423`, `fleet/claim.rs:174-177`, `engine/aura-engine-cloud/src/mesh.rs:115-156`) |
| **Member → aura-api** | never | none | none | none | **The user's ZID access token reaches the node every turn** (`surface/aura-app/src/event_loop/cloud/submit/mod.rs:241`, `:456`; `surface/aura-node/src/gateway/session/state/apply.rs:62`) |
| Member → model gateway | member | Gateway-only token (I7) | `aud` the gateway, one agent | 15 min | The user's ZID token (as above) |
| Member → GitHub | member | `bxds_` placeholder, swapped by boxd's egress | One repository; contents, PRs, workflows write | 1 h, re-minted | Shared by every owner of that repository (`engine/aura-engine-cloud/src/names.rs:183-189`, `github/app.rs:112-113`, `:406`) |
| Member → `BLD1` | member | Per-build capability on stdin | `GET /v1/builds/<id>/packed` | That build | As designed (`engine/aura-engine-cloud/src/build_cache/mod.rs:320-324`, `build_cache/fetch.rs`) |
| Hub → `BLD1` | hub | Its boxd key, through file calls | Request and outcome files | The key | As designed (`engine/aura-engine-cloud/src/build_cache/request.rs:4-16`) |
| Hub → `MRU1` | hub | Node token | `/v1/queue/*` | No expiry | As designed, but the token also opens the runner's other routes |
| Hub → boxd API | hub | An `org`-kind key of the central account's org, minted for it by aura-api (C28) | The org's **shared** machines: today every user's members, `BLD1`s and `MRU1`s there (the single-org limit, §4); not `HUB1` or any other hub, which are private | 90 days, revocable | Handed over at making; used from P6b |
| aura-api → hub | never | none | none | none | As designed: aura-api calls no hub |

## 4. The unit: one hub per user per org

**Decision D2: one hub per user per org.** This is already the
`hubs` row's key (code 52, key = the user's id, under the org's RLS:
`repos/aura-api/README.md`, "Hubs").

- *Per channel* (rejected). Every channel of a user would need the same
  plan tokens, GitHub App key, vault and boxd key. So N hubs would mean
  N copies of the same secrets, which is a larger blast radius, not a
  smaller one. It would also cost €30 to €60 a month per channel, and
  mail between channels would cross machines.
  - Channels are already kept apart where it counts. Every agent is on
    a machine of its own (Z4), mail crosses only through the hub's
    checks (`engine/aura-engine-cloud/src/hub/links/sender.rs`, `one_user` in `engine/aura-engine-cloud/src/hub/links.rs:160-170`),
    and a coordinator's reach is its channel's roster.
- *Per org, shared by several users* (rejected). One hub would hold
  several users' plan tokens and call aura-api with several users'
  tokens, breaking D1's "a hub leaks only its own user". Per-org Postgres
  roles (plan P13) don't change that.
- *Per user, across orgs* (rejected). The org is aura-db's tenancy
  boundary: `keyed_rows` RLS is `org_id = aura_current_org()`
  (`repos/aura-db/crates/aura-db/migrations/0003_keyed_rows.sql:40-42`). One hub serving two
  orgs would mix their rows in one store.
- **Other users' hubs.** Every user's hub is made by aura-api in one
  central boxd account (`docs/aura-in-the-cloud.md` C17, superseded
  2026-12-12), in **one org** of that account for now. Every hub is
  private (made by the central account's `member` key), so no hub's
  `org`-kind key reaches another hub (each hub's fence check proves it
  for its own machine, and an `org`-kind key reaches only shared
  machines). The mesh refuses mail that crosses users (`one_user`).
  - **Known limit: users sharing the one org are not isolated from each
    other's agents.** Every machine a hub places is shared (so its own
    key reaches it), and an `org`-kind key reaches every shared machine
    of the org. So one user's hub key reaches every other user's
    members, runners and providers in the org: create, destroy and
    `Exec` as root. The hub runs the same build as its user's members,
    named by their desktop (`aura-in-the-cloud.md` C32), so a user who
    builds their own Aura chooses the code that holds that key. What
    keeps it from reaching another user is that aura-api refuses a hub
    on a user's build while another user's hub runs in the org (409
    `CLOUD_ORG_SHARED`), and fetches builds only from the org's shared
    build providers and runners; the key itself stays on its hub
    (`0600`, user `aura-hub`, no sudo). Before a second user's agents
    run in that account, one of these must land, and nothing built so
    far closes either off:
    1. **An org per user** in the central account, made at the user's
       first hub (boxd's `CreateOrg` needs an interactive session, so
       this waits on boxd too, or on a pool of orgs made ahead).
    2. **Label-scoped keys** (I10): a hub key limited to machines
       labelled `aura.user=<its user>`, which aura-api already puts on
       the hub and can put on everything a hub places.
  - Multi-user isn't built: the route makes one hub per user and labels
    it with the user's id, but nothing yet checks that only one user's
    agents run in the org.

## 5. The user's rule: hubs call aura-api only with their user's token

**Decision D1.** No hub or coordinator holds an internal or service key
to aura-api or the database. Every request a hub makes to aura-api
carries a token issued for its owning user, and aura-api scopes it to
that user's rows through aura-db's tenancy (`TenantTx`: `set_config`
of `app.org_id` and `app.user_id`, `repos/aura-db/crates/aura-db/src/tenant.rs:34-43`).

Why it matters: a database credential is not a per-user boundary. The
shared role owns the tables. A client holding it can `set_config` any
org id, or turn row-level security off. So **`DATABASE_URL` anywhere
outside aura-api is every user's data.** The plan's §5 puts
`DATABASE_URL` in the hub's vault, and D1 overrides that: the hub never
gets it (I4).

### 5.1 Staying signed in while the user is away

ZID access tokens last 15 minutes, and a hub runs for days with no
device attached.

| | A. The hub holds the user's ZID refresh token | **B. aura-api exchanges a hub grant for hub tokens (chosen)** |
|---|---|---|
| What is on the hub | A ZID refresh token, from the plan's second OPAQUE sign-in or a zauth machine key | An Ed25519 key pair the hub made itself; aura-api holds only its public key |
| What a thief gets | A full-user credential at zauth, renewable until the session is revoked. It works at **every** route of aura-api (Notes, uploads, the device relay, which commands the desktop, the `hubs` row) and at every service that takes ZID tokens | Hub tokens for that user's hub routes only, and only while the grant is live; no Notes, no relay, no ZID token, no other service |
| Bearer secret at rest | Yes (the refresh token) | None. A hub token is useless without the private key (5.2) |
| Revocation | Revoke the session in ZID; the hub's refreshes fail | Any device: `DELETE /v1/hub/grants/<hub>`, or retire the hub; refused within 60 s |
| Needs from ZID | A second sign-in at activation, or machine keys (asked, not offered) | Nothing |
| Needs from aura-api | Nothing new | A grant table, a token route, a signing key, DPoP checks (I2) |
| Rotation hazard | zauth ends the whole session when a spent refresh token is replayed, so two refreshers cut each other off | None. Exchanges spend nothing |

**Recommended: B.** It makes D1 hold in the strong sense: what the hub
holds can't act as the user anywhere but on the hub's own routes. It
also removes the plan's hardest manual step, the second password entry
at activation.

How B works:

1. **Grant.** At activation, `aura hub serve --activate` writes an
   Ed25519 key pair next to the X25519 handoff key, `0600`, owned by
   `aura-hub`. The device reads the public key over boxd `Exec`. It
   then calls `POST /v1/hub/grants` with the user's own ZID token,
   requiring a sign-in less than 10 minutes old (the token's `iat`).
   aura-api stores a grant: `hub_id`, user, org, the public key's
   thumbprint, scopes, `created_at`, `expires_at` (90 days, like the
   boxd key) and `revoked_at`. The grant lives in `keyed_rows`, new
   code 53 `hub_grants`.
2. **Renewal.** Any device of the user that attaches while the grant
   has 30 days or less left extends it. From 14 days before expiry,
   every client says "Open Aura on a device to renew your hub". An
   expired grant stops only the hub's calls to aura-api: the record
   copy and the heartbeat. Agents keep running.
3. **Exchange.** The hub calls `POST /v1/hub/token` with a JWT assertion
   it signed: `iss` = `hub_id`, `aud` = that route's URL, a fresh
   `jti`, and `exp` within 60 s. aura-api checks the signature against
   the grant, that the grant is live, and that the `hubs` row is
   `active` with that `hub_id`. It returns a **hub token**: an EdDSA JWT
   signed with aura-api's own key, carrying `sub` (the user), `org`,
   `hub_id`, `scope`, `cnf.jkt` (the key's thumbprint) and a 15-minute
   `exp`. aura-api publishes its public key at
   `/.well-known/jwks.json`.
4. **Use.** Each request sends `Authorization: DPoP <hub token>` and a
   `DPoP` proof (5.2). aura-api's `Caller` gains a second principal,
   `Principal::Hub { user, org, hub_id, scopes }`, next to today's
   user. The tenant comes from the token exactly as for a user, so RLS
   applies unchanged.
5. **Scopes** (fixed, none chosen by the hub):
   - `hub:self`: heartbeat and `state` of its own `hub_id` only.
   - `hub:records`: the record copy (I4).
   - `hub:key`: the P13 key release.
   - `hub:uploads`: read and write the user's uploads, only once the
     cloud hub serves attachments.

   Refused for a hub principal: Notes, the device relay, `/v1/sign-in`,
   registering or replacing a hub, changing its `domain` or
   `public_key`, and grants.
6. **Liveness.** aura-api checks the grant and the `hubs` row on every
   request. It caches that check 60 s, as it caches introspection
   today, so a revocation bites within a minute, not at the token's
   expiry.

### 5.2 Binding tokens to the hub's key

**Decision D3: DPoP-style proofs (RFC 9449) with the hub's Ed25519
key; not mTLS.**

- Vercel terminates TLS and doesn't hand client certificates to a
  function, so mTLS would need a proxy in front of aura-api. DPoP is
  checked in aura-api's own code.
- Each proof is a JWT signed by the hub's key, with `htm`, `htu`, `iat`
  (±60 s) and `jti`, sent alongside the hub token. aura-api checks that
  the proof's key thumbprint is the token's `cnf.jkt`.
- **What it stops.** A hub token copied out of a log, a crash dump, a
  proxy or a backup can't be replayed from anywhere else. The grant
  itself is a public key, so nothing on the hub's disk is a bearer
  secret for aura-api.
- **What it doesn't stop.** An attacker running code on `HUB1` as
  `aura-hub` can sign proofs too. Binding narrows a theft to "while on
  the box". It doesn't make a compromised hub harmless. The P13 wrap of
  the private key (5.4) narrows a copy of the disk alone.
- `jti` replay: proofs expire in 60 s. aura-api keeps seen `jti`s for
  that minute only where it already has a store (`keyed_rows` code 54,
  pruned). Without one it relies on the 60 s window, which is
  acceptable because the proof is bound to one method and URL.

### 5.3 What a compromised hub can still do, and how the user stops it

With the design in place, an attacker running as `aura-hub` on `HUB1`
can, while the grant is live:

- Heartbeat its own hub and write its record copy, which is that user's
  channel data. It already holds that data in its own store.
- Fetch the P13 wrapping key (`hub:key`), which opens its own store key:
  data it already has.
- Read and write the user's uploads, once `hub:uploads` exists.

It can't:

- Reach Neon (it holds no credential).
- Act as the user at zauth, at any other service, at Notes, or at the
  device relay. So it can't command the desktop.
- Move the `hubs` row's `domain` or `public_key` to catch the user's
  devices.
- Touch another user's rows (the token's `sub`, then RLS).
- Reach another user's hub (a separate boxd account).

**What it holds besides aura-api is the larger loss**, and it is the
plan's §5 list:

- integration secrets (through the vault, which opens with the store
  key);
- plan refresh tokens;
- the GitHub App private key (installation tokens for every repository
  the App is installed on);
- the boxd key, which is root on every shared machine of the org: every
  member, the coordinator, `BLD1` and `MRU1` (not `HUB1`, which is
  private, §7).

**Revocation, in order** (I9 adds `/cloud revoke-hub` to do the first
three):

1. **aura-api:** any device runs `DELETE /v1/hub/grants/<hub>` (or
   retires the hub). Hub calls stop within 60 s.
2. **boxd:** delete `aura-hub-<install>` in boxd's console, or let the
   device delete it with its own key. Placements, `Exec` and file calls
   stop at once. Then stop `HUB1` with the device's key.
3. **GitHub:** generate a new App private key and delete the old one in
   the App's settings. Installation tokens already minted die within an
   hour.
4. **Plans:** sign out the Claude and ChatGPT sessions in their own
   account pages. This revokes the refresh tokens the hub held.
5. **Integrations:** rotate each integration's secret at its provider;
   the vault's `vault_audit` rows list them.
6. **Restore:** run a new hub from a backup taken before the compromise,
   with a new key pair and grant.

### 5.4 The zauth machine key and the P13 wrap

**Decision D4: under B the hub holds no ZID session, so the per-hub
zauth machine key (the plan's open question to the ZID team) and the
second OPAQUE sign-in are both dropped.**

- The hub needs zauth only for the JWKS, to check its clients.
- Its owner for the door comes from its grant's `sub`, not from a
  session. Today it comes from a session: `surface/aura-cli/src/runner/hub.rs:29-41`.
- The one remaining use of a ZID token by the hub today is handing it to
  members for model calls. I7 replaces that.
- P13's wrapping key is released to `Principal::Hub` with scope
  `hub:key`, not to "the hub's ZID session". It is fetched at start and
  kept in memory only. A copy of `HUB1`'s disk then opens nothing
  without a live grant and the private key, and P13 also wraps the
  private key with a key derived from the released one. Revoking the
  grant makes a stolen disk inert.

### 5.5 Gaps against today's `/v1/hub` and the hub's code

| Gap | Where | Closed by |
|---|---|---|
| aura-api knows one principal, the user. Every route takes any ZID token, a hub's included | `repos/aura-api/crates/aura-api/src/auth/mod.rs:23-39` | I2 |
| The token's `session_id` and `iat` aren't parsed | `repos/aura-api/crates/aura-zauth/src/jwt.rs:45-51` | I1 |
| `session_id` in `POST /v1/hub` is whatever the body says. `GET /v1/hub` returns it, so any token of the user can echo it and replace a **live** hub's `domain` and `public_key`, steering devices to another machine | `repos/aura-api/crates/aura-api/src/hubs/mod.rs:72-96`, `decide` at `:127-157`; `repos/aura-api/crates/aura-api/src/routes/hub.rs:73-81`, `:85` | I1 |
| `DELETE /v1/hub` then `POST` takes over any hub, with any token | `repos/aura-api/crates/aura-api/src/routes/hub.rs:137-147` | I1 |
| The heartbeat needs only a matching `hub_id` | `repos/aura-api/crates/aura-api/src/routes/hub.rs:114-134` | I1, then I2 |
| No grants, token route, signing key, JWKS or DPoP | not found in `repos/aura-api/crates/aura-api/src/routes/mod.rs:51-119` | I2 |
| aura-api never checks that its role obeys RLS. aura-db computes `bypasses_rls` and aura-api throws it away | `repos/aura-db/crates/aura-db/src/pool.rs:139-147`; `repos/aura-api/crates/aura-api/src/accounts.rs:72-74` | I1 |
| `keyed_rows` RLS is by org only. User separation there relies on every org being personal | `repos/aura-db/crates/aura-db/migrations/0003_keyed_rows.sql:40-42` | I2 (the hub principal also filters on user), Phase 7 |
| No rate limits and no audit log in aura-api | `repos/aura-api/crates/aura-api/src/routes/mod.rs` (only body limits and timeouts) | I2 (audit rows for grants and exchanges) |
| The hub's Postgres copy connects to Neon directly with the shared credential | `surface/aura-app/src/db_shadow/mod.rs:48-52`, `:168`; `docs/postgres-migration.md` D12 | I4 |
| The plan's §5 moves `DATABASE_URL` into the hub's vault | `docs/aura-in-the-cloud.md` §5 table | I4 overrides it |
| ~~`aura hub serve --listen` needs a ZID session on the hub for its door~~ | `surface/aura-cli/src/runner/hub.rs` (`door_owner`) | Fixed by I3 (q1577): a cloud hub's door owner is its grant's user, and it refuses a ZID session; a desktop hub's is still its ZID session |
| The harness has no `/v1/hub` client: no registration or heartbeat | not found | I3 |
| The user's ZID access token goes to every cloud member with each turn | `surface/aura-app/src/event_loop/cloud/submit/mod.rs:241`, `:456`; `surface/aura-node/src/gateway/session/state/apply.rs:62` | I7 |

## 6. What an attacker gets

"Member" includes the coordinator's machine. Agents run as the login
user, who has passwordless sudo on boxd. So assume an agent that turns
hostile, or a prompt injection that takes it over, is root on its own
machine.

### A member is compromised

| | Today | After I1 to I8 |
|---|---|---|
| Its own machine | Root | Root |
| Other members | **Mail as any agent id the directory doesn't know** to every same-owner peer in its project, with the shared mesh token, straight to their public domains (`engine/aura-engine-cloud/src/mesh.rs:115-156`; the `_ => None` in `hub/links/sender.rs:45` and in the node's `peer_forgery`, `surface/aura-node/src/gateway/handlers/cloud/mesh.rs:75-81`) | None. Members accept only the hub; mail goes through the hub as the member's own agent |
| aura-api | **The user's ZID access token**, renewed every turn: Notes, uploads, every device's published state and chat, commands to the desktop through the relay (`repos/aura-api/crates/aura-api/src/routes/devices/mod.rs:101-123`), and replacing the `hubs` row | None. It holds a gateway-only token |
| Neon | No credential, and Neon's endpoint needs one | Same |
| The hub | Frames as itself; C2 calls for its own agent only (`engine/aura-engine-cloud/src/hub/integration_calls.rs:189-221`) | Same, plus unknown sender ids refused |
| GitHub | Pushes, PRs and workflow edits to its repository through the placeholder, shared with every owner of that repository | Pushes and PRs to its repository; no `workflows`; the target is protected, so only the queue lands |
| Plans | Uses (can't read) the plan tokens bound to its machine, until the hub rotates them | Same |
| Other hubs, other users | Nothing | Nothing |

### A hub is compromised

| | Today (the plan after P6b) | After the design |
|---|---|---|
| Neon | **Every user's rows**, through the shared `DATABASE_URL` in its vault (§5 of the plan, `db_shadow`) | Nothing |
| aura-api | Everything its user's ZID session can do, renewable | Its own hub routes, while the grant lives (5.3) |
| The user's devices | Commands to the desktop through the relay | Nothing |
| Its user's secrets | All: vault, plan tokens, GitHub App key, boxd key | All (5.3; the price of one hub per user) |
| Machines | Root on every shared machine of the org | Same, until boxd offers narrower keys (I10); never `HUB1`, which is private (§7) |
| Other users and their hubs | Every user's rows through Neon | Nothing |

### Other zones

- **`BLD1`.** It holds a read-only GitHub token and the attest key, and
  can serve a planted build. The hub adopts only attested records, but
  the attest key is on `BLD1`. So a root compromise of `BLD1` can attest
  a planted build, which members then run. P13's builds vouched for
  outside the fleet cover the hub's own build; members stay exposed to
  this until the same check covers them. Recorded as a known limit.
- **`MRU1`.** It runs agent-written checks (`cargo test` and pre-ship
  checks) as the node's user, not in the jail
  (`exec/aura-exec-merge-queue/src/checks/mod.rs:234-253`). Any branch's
  tests can therefore use the repository's write placeholder and land
  or rewrite branches. I8 moves checks into the jail (section 10).
- **aura-api.** It holds the database and, from I2, its signing key. It
  can mint hub tokens, but they only work at aura-api itself. It can't
  reach a hub: the door checks zauth's signatures, which aura-api can't
  forge, and it holds no boxd key. It sees record bodies only sealed
  with each hub's store key.
- **A device.** It holds the user's boxd key and ZID session: everything
  of that user, as the laptop does today. Out of scope here.

## 7. One boxd org

The user chose one org for all of a user's machines. That drops the
plan's hub org (C27). The rule that no key the hub holds reaches `HUB1`
still holds, through boxd's line between private and shared machines,
as P6a builds it (`aura-in-the-cloud.md`, C27 and C28):

- **Decision D5: one org, with boxd's private/shared line as the
  fence.**
  - The hub's key is an `org`-kind key minted for it, which boxd lets
    reach only the org's **shared** machines. Every machine the hub
    places is shared; `HUB1` is private, so the hub's key never reaches
    it. It expires in 90 days, is rotated by a desktop at 30 days left,
    and is deleted by `/cloud deactivate`.
  - The device's own key never leaves the device; only it reaches
    `HUB1` (activation, handoff, updates).
  - `HUB1` stays `isolated` and private (no in-machine boxd CLI and no
    metadata adapter, so nothing on `HUB1` gets a token without the
    hub's key).
  - Members stay isolated and hold no boxd credential: the
    `machine_env.rs` deny list refuses `BOXD_` and every name with
    `KEY` or `TOKEN` (`engine/aura-engine-cloud/src/machine_env.rs:31-51`).
  - The start check "a hub whose key reaches `HUB1` refuses to start"
    stays: it is checked live at activation and at each handoff, and
    a cloud hub runs it at each start with the key in its key file
    (built in P6a-3c, `aura-app` `hub_fence`).
- **What it costs.** The hub's key is still root on every shared
  machine of the org: every member, the coordinator, `BLD1` and `MRU1`.
  Other people in the org reach those machines too, and activation
  names them for the user to confirm before anything is made (built in
  P6a-3c). The `aura-hub` user without sudo (P6a) keeps an exploit
  of the hub's parser from root in one step, but such an attacker reads
  the vault and takes the boxd key.
- **What narrows it** is a boxd key limited to machines by label or
  creator (the plan's "To ask boxd", item 1): the hub's key could then
  reach only this install's machines (I10).

## 8. Decisions

| # | Decision |
|---|---|
| D1 | No hub or coordinator holds a service key to aura-api or the database. Every hub request carries a token issued for its own user and is scoped to that user's rows. `DATABASE_URL` exists only in aura-api, overriding the plan's §5 line that puts it in the hub's vault |
| D2 | One hub per user per org (the `hubs` row's key). Not per channel, not per org of many users |
| D3 | Hub tokens come from an aura-api exchange of a hub grant: 15 minutes, bound to `hub_id` and to the hub's own Ed25519 key with DPoP proofs, limited to the hub's routes, revocable within 60 s. Rejected: the hub holding the user's ZID refresh token; mTLS (Vercel can't check client certificates) |
| D4 | The hub holds no ZID session. The second OPAQUE sign-in and the zauth machine-key question are dropped; the door's owner comes from the grant |
| D5 | One boxd org is accepted. The hub's key is its own `org`-kind key, reaching only shared machines, expiring and revocable; `HUB1` is private and isolated, so the key never reaches it, which activation and each handoff check; label-scoped boxd keys are the next narrowing to ask for |
| D6 | Members talk only to their hub. The shared project mesh token and direct peer mail are removed; peer mail goes through the hub's sender checks, which refuse unknown sender ids |
| D7 | Node tokens expire after 24 h and open only the routes of the machine's role (agent, runner or provider) |
| D8 | Members never receive a ZID token. Model calls billed through ZID use a gateway-only token aura-api issues to the hub per agent |
| D9 | The merge queue runner runs agent-written checks in the build jail, with no GitHub credential in reach; members' installation tokens lose `workflows`, and the target branch is protected so only the queue lands |
| D10 | The hub's record copy goes through aura-api routes as sealed bodies under the hub token; aura-api is Neon's only client |

## 9. Steps to close the gaps

Ordered. Sizes: S is one merge-queue entry, M two or three, L more. The
plan's security order still holds: **no key moves onto a cloud hub
(P6b) before I1 to I7 land.**

| Step | Size | Where | What | Fits |
|---|---|---|---|---|
| **I1. Lock the `hubs` row** | S | aura-api, aura-zauth | Parse `session_id` and `iat`. `POST /v1/hub` replaces a live hub only with a sign-in under 10 minutes old, and keeps the row's `session_id` equal to the caller's token's. `DELETE` needs the same freshness. Refuse to start when `bypasses_rls` is true. Tests: echoing `session_id` with another session gets 409; a stale sign-in can't retire a live hub | Before P6a registers a cloud hub |
| **I2. Hub grants and hub tokens** | M | aura-api, aura-db (code 53, 54) | `POST/DELETE /v1/hub/grants`, `POST /v1/hub/token`, `Principal::Hub`, DPoP checks, the scope table, aura-api's signing key and JWKS, per-request grant liveness (60 s cache), audit rows for grants and exchanges. Every route says which principals it takes; Notes and the relay refuse `Hub` | Before P6b |
| **I3. The hub signs in with its grant** | M | harness: `hub_serve`, `aura-cli` `runner/hub.rs`, activation | The Ed25519 key at `--activate`; the device makes the grant; an assertion and DPoP client; registration, heartbeat and the door's owner from the grant; a cloud hub refuses to start with a ZID session on disk. Replaces the plan's second OPAQUE sign-in | With P6a and P6b |
| **I4. The record copy through aura-api** | M | aura-api routes `/v1/hub/records/*`; harness `db_shadow`, `aura-store-shadow` | Sealed bodies and digests under the hub token, with the hub's `writer_id`. A cloud hub refuses `DATABASE_URL` and never puts it in its vault. Local hubs follow, then the harness loses its Postgres driver | With P6b; local hubs with P9 |
| **I5. Members talk only to the hub** | S | harness: `fleet/claim.rs`, `fleet/mod.rs`, `engine/aura-engine-cloud/src/mesh.rs`, node `cloud/mesh.rs`, `hub/links/sender.rs` | Drop the project mesh token and peer URLs from the directory; `/v1/mesh/mail` accepts only the node token; the hub relays peer mail (it already relays when a socket is down); unknown sender ids are refused on both sides | Before P6b |
| **I6. Narrow node tokens** | S | harness: `auth_mw.rs`, `cloud_node/mod.rs`, `fleet/claim.rs`, `fleet/machine_claim.rs` | A 24 h expiry with re-claim over `Exec`; routes by role (`/v1/queue/*` only on a runner, `/v1/builds/*` only on a provider); a node refuses its routes after expiry | Before P6b |
| **I7. No ZID token on members** | M | harness `cloud/submit`, node session; aura-api (`scope=gateway`); the model gateway | The hub exchanges a gateway-only token per turn (`aud` the gateway, `sub` the user, the agent's id, 15 min). The gateway accepts aura-api's JWKS for that audience. Until the gateway does, ZID-billed models are refused on cloud members, which run on plan tokens | Before P6b (after it the hub has no ZID token to hand on) |
| **I8. The queue and GitHub** | M | harness `aura-exec-merge-queue` `checks/`, `build_cache/jail.rs`, `github/app.rs`, `names.rs` | Checks run in the jail as `aura-build` with no GitHub egress and the token out of reach; members' tokens without `workflows`; per-owner `AURA_GH_` names. The user protects each target branch so only the queue lands | With P8b |
| **I9. Revoke a hub** | S | harness CLI, desktop | `/cloud revoke-hub`: deletes the grant, deletes the boxd key, stops `HUB1`, and lists what the user must rotate by hand (App key, plan sessions, integrations: 5.3) | With P13 |
| **I10. Narrower boxd keys, the P13 wrap** | L | boxd, aura-api, harness | When boxd offers label-scoped keys, fence the hub's key to member, runner and provider machines. P13's wrapping key is released to `hub:key` and also wraps the hub's private key | P13 |

### What only others can provide

- **The user**:
  - Set aura-api's hub-token signing key (`AURA_API_HUB_SIGNING_KEY`,
    an Ed25519 key) in the Vercel project (I2), and the P13 wrapping
    secret there later.
  - Confirm in Neon that aura-api's role is neither superuser nor
    `BYPASSRLS`; I1 then enforces it.
  - Give Aura's one GitHub App the Commit statuses and Administration
    permissions, its callback URL and OAuth-during-install, put its key
    and client secret in aura-api (configuration.md, "Where a token's
    permissions come from"), then run `/github protect` on each target
    (I8, section 10; configuration.md, "Only the merge queue lands on
    `main`").
  - Rotate the GitHub App key, plan sessions and integration secrets
    after a hub compromise (I9 lists them).
  - Approve D5, the accepted risk of one org: the hub's key reaches
    every shared machine of it.
- **ZID**: nothing. D4 withdraws the machine-key question. A zauth token
  exchange (RFC 8693) would let zauth issue hub tokens instead of
  aura-api, but it isn't needed.
- **boxd**: keys limited by machine label or creator. This matters more
  in one org (§7); it is the plan's ask 1. Asks 2, 3 and 5 still apply.
  Private networking between isolated machines is not needed: I5
  removes member-to-member traffic.
- **The model gateway's owners**: accept aura-api-issued tokens with
  `aud` the gateway (I7).

## 10. As built

What building I1 to I9 settled that the sections above left open. Each
is the conventional choice; change it here if it should be otherwise.

### I1: the `hubs` row

- "A sign-in under 10 minutes old" is read from the token's `auth_time`
  when zauth sends one, else its `iat`. zauth's access tokens carry
  `iat` only, and a refreshed token has a new `iat`, so in practice it
  means "a token issued in the last 10 minutes": a device gets one by
  refreshing, a token copied 11 minutes ago doesn't pass. Clients get
  401 `FRESH_SIGN_IN_REQUIRED` and refresh.
- A hub is *live* while it is `active` or `moving` and heard from in
  the last 10 minutes. Only a live hub needs the fresh sign-in, both to
  change (`POST /v1/hub` from its own session or device) and to retire
  (`DELETE /v1/hub`). An `activating`, `retired` or silent one is
  replaced or retired by any sign-in of its user, as before.
- A heartbeat with a ZID token must come from the session that
  registered the hub (409 otherwise). With I2, a hub beats with its hub
  token instead.
- RLS is enforced in two steps, so a production role that still
  bypasses RLS doesn't take aura-api down on deploy: I1 reads the role
  once per process, logs an error when it bypasses, and reports it at
  `/health/ready` (`role`); I1b switches `RLS_POLICY` to `Refuse` once
  production reports `obeys_rls`.

### I2: grants and hub tokens

- The assertion's `sub` names the user, besides `iss` naming the hub:
  aura-api finds the grant in that user's tenant, since row-level
  security gives it no lookup across tenants. Nothing in it is trusted
  until the grant's key verifies the signature.
- A grant exchanges while its `hubs` row is `activating` or `active`
  with its `hub_id`, so an activating hub can get a token and then mark
  itself `active` with its first heartbeat (`"state": "active"`, the
  one state change `hub:self` allows).
- A new grant for the same hub replaces the old one (a new key), with
  the same fresh sign-in. `POST /v1/hub/grants/{hub_id}/extend` takes
  any sign-in of the user and only extends a live grant with 30 days or
  less left; `DELETE` takes any sign-in.
- Scopes granted: `hub:self`, `hub:records` and `hub:gateway` (the
  gateway tokens of I7, a scope the table above didn't name). `hub:key`
  and `hub:uploads` come with P13 and the cloud hub's attachments.
- An assertion's `jti` is spent once in `keyed_rows` code 54 (pruned as
  later ones are spent). A DPoP proof's `jti` is spent once per Vercel
  instance, in memory, for two minutes; across instances the proof's
  minute and its binding to one method, URL and token are the bound.
- Audit rows (code 55) record `grant.created`, `grant.extended`,
  `grant.revoked` and `token.issued`; rows older than 90 days are
  pruned when a grant changes.
- The signing key is `AURA_API_HUB_SIGNING_KEY`, 32 bytes of base64
  (`openssl rand -base64 32`); its key id is its RFC 7638 thumbprint.
  Without it the exchange answers 503 and nothing else changes.
  `AURA_API_ORIGIN` (default `https://api.aura.ai`) is the tokens'
  `iss` and `aud`, and the origin proofs and assertions name.

### I3: the hub signs in with its grant

- The key is `AURA_HOME/hub/hub.key` (`0600`, in a `0700` folder), made
  by `aura hub key`, which prints its public JWK for the device. The
  device grants it with `aura cloud grant-hub --key ...` (renewing its
  ZID token so the sign-in is fresh), and `aura hub granted --hub-id
  --user` keeps what the hub needs in `AURA_HOME/hub/hub_grant.json`.
  Since hubs are made by aura-api (`POST /v1/hub/cloud`, whether
  `aura cloud activate` or a coordinator's switch flipped to the cloud
  calls it; `docs/aura-in-the-cloud.md` P6a, "The switch"), aura-api
  runs `aura hub key` and `aura hub granted` over boxd `Exec` with the
  central account's key and writes the grant itself, for the caller and
  only within their fresh sign-in (under 10 minutes; the desktop renews
  its token before each poll). The hub still gets no ZID token: only
  its id, its user's id and aura-api's origin.
- `aura hub serve --cloud` refuses to start with a ZID session on disk
  or a `DATABASE_URL`, lets in only the grant's user at its door, and
  beats every minute (the first beat marks it `active`). A grant that
  is no longer live is logged once; agents keep running.
- The hub's client (`aura-hub-client`, in aura-api's workspace and used
  by path, like `aura-zauth`) is the one aura-api's own tests use.

### I4: the record copy through aura-api

- `POST /v1/hub/records/{op}` under the hub token (`hub:records`), its
  wire shared through `aura-hub-client::records`. aura-api writes as the
  hub's own writer, its `hub_id`, whatever the hub says; aura-api's own
  tables (codes 50 to 55) are out of reach.
- A cloud hub copies in shadow mode only; read and primary modes stay
  with hubs that have a `DATABASE_URL` until local hubs move (P9).
- A domain's pass lands in one transaction, as against Postgres. One
  whose rows are over 3 MB goes table by table instead, to stay under
  Vercel's 4.5 MB body: each table lands whole, and the next pass evens
  out the rest.
- Known limit: a blob chunk whose request is over Vercel's 4.5 MB body
  limit doesn't copy from a cloud hub and is retried each pass. Chunks
  are up to 8 MB before compression; a smaller chunk for the API copy
  is the follow-up if it shows up.

### I5: members talk only to their hub

- Every claim carries a mesh token of its own that no other node holds,
  so a node of an older build, which would still take a peer's mail
  with it, gets one no peer has. Nodes of this build take mail only
  with the node token.
- The directory never carries a peer's URL; every mail goes to the hub,
  which checks its sender and forwards it.
- A sender the hub doesn't know is refused. Known means: the agent the
  directory places on that machine, an agent its record names as
  spawned there, or an agent row of the machine's last process list
  (sent every second on the same socket as its mail, so a spawned agent
  is listed before its first mail).

### I6: node tokens

- A claim names the machine's role (`agent`, `runner`, `provider`) and
  how long its token lasts, in seconds from when the node takes it (no
  clock skew between hub and node).
- `/v1/queue/*` opens only on a runner; `/v1/builds/*` on a runner or a
  provider, since a runner serves the build cache it publishes too.
  Another role's route answers 403. A claim from an older hub, with no
  role or expiry, opens every route until the next claim.
- Agent machines' tokens last 24 hours. The hub claims an awake, idle
  machine again after 20 hours, and any machine at its next wake once
  its claim is that old; a busy machine is never claimed mid-call.
- The merge queue runner's and the build provider's tokens last 24
  hours too. The fleet keeps their claims (machine, role, git access) by
  machine name and claims a running one again after 20 hours, on the
  hub's 30-second maintenance tick (`VmFleet::renew_machine_claims`). A
  machine on standby keeps its node and is looked at again next tick. A
  hibernated or stopped one lost its node's claim with the node, and a
  gone one is forgotten: its next start claims it anew, as it always
  did.
- Every claim of one of those machines, a renewal or a start that finds
  it running, swaps its new token into the same cell (`fleet::NodeToken`).
  The `NodeClient` the app's runner link holds was made from that cell
  (`NodeClient::renewable`), so it calls with the new token at once and
  the link is never cut or made again. Claims of one machine go through
  its claim gate, one at a time.
- A call that raced a claim (the node took the new token, the hub had
  not swapped it in yet) is refused with 401. It waits for the claim
  under way to end and goes again once with the new token. A 401 with
  the token unchanged stands: the claim is gone or expired, and the
  app's supervision starts the runner again, which claims it. The
  runner's live socket checks the token only when it opens, and reopens
  with the current one.
- Choices: the hub renews a busy runner too, unlike an agent's machine,
  since its calls follow the cell and the 401 resend covers the swap;
  the node keeps accepting only the latest claim's token, with no grace
  period for the one before. Calls sent over boxd's exec API (a recall
  of an agent whose domain is down) aren't resent; runners aren't
  reached that way.

### I7: no ZID token on members

- `POST /v1/hub/gateway-token` (scope `hub:gateway`) issues a token per
  agent turn: `aud` `aura-gateway`, `sub` the user, `agent` the agent,
  `hub_id`, 15 minutes, signed with the hub-token key and published at
  `/.well-known/jwks.json`.
- A cloud hub sends members that token, never a ZID token; a hub with
  a ZID session (the desktop's) still sends its ZID token until the
  gateway takes the new ones.
- The model gateway accepts them (`repos/aura-gateway/crates/auth/src/aura_api/`):
  EdDSA, aura-api's JWKS (cached five minutes, fetched again for an
  unknown key id), `iss` `AURA_API_ORIGIN` (default
  `https://api.aura.ai`), `aud` `aura-gateway`, billing `sub`. Wrong
  audiences (aura-api's hub tokens included), expired tokens and bad
  signatures are refused; ZID tokens still work. Until the live gateway
  runs that code (the top-level `docs/monorepo.md`, 10.9: Render deploys it from this
  repo only after the switch), ZID-billed models fail on a cloud hub's
  members, which run on plan tokens; the desktop's members are
  unchanged.

### I9: revoking a hub

- `/cloud revoke-hub` says what it does; `/cloud revoke-hub confirm`
  (or `aura cloud revoke-hub --yes`) revokes the grant with the user's
  own sign-in, hibernates the machine the `hubs` row names with the
  device's boxd key (its disk kept for a look), and lists what to rotate
  by hand. The `hubs` row is left; a new hub replaces it once it is
  stale.
- The hub's boxd key is deleted by P6a's `/cloud deactivate` (C28);
  until P6b hands the hub a key, it holds none.

### I8: the queue and GitHub

- **Checks in the jail.** A cloud runner runs every build, test and
  pre-ship check, and every rerun the queue makes of one, as
  `aura-build` in transient systemd units
  (`exec/aura-exec-merge-queue/src/checks/jail/`): a clone of its own
  under `/var/lib/aura-build/checks/<repo>/`, fed from a bare copy the
  node pushes the commits to; a prepare step with network that runs
  nothing of the tree's (checkout, toolchains with their components and
  targets, `cargo fetch` of each workspace); then the check with
  `PrivateNetwork`, `ProtectHome`, `ProtectProc=invisible`, no container
  socket and an environment from nothing but the queue's variables. The
  node's home, with its `bxds_` placeholder, git credentials and `gh`
  login, doesn't exist for it. The runner's spec carries `checks`
  (`jail` by default, also for a spec saved before); `AURA_QUEUE_JAIL=0`
  on the hub sends `unconfined`. merge-queue-runner.md, "Checks in the
  jail", has the details.
- **Members' tokens without `workflows`.** `mint` and `mint_id` ask
  `contents` and `pull_requests` only. The runner's token
  (`RepoSync::lander`, `mint_land`) keeps `workflows` in a secret of its
  own, `AURA_GHQ_<install>_<repo>`, attached to runners found from
  before; an agent machine that asks for it is refused
  (`fleet/provision.rs`). An older runner node, which refuses
  `AURA_GHQ_` names, is claimed with the members' secret until its
  upgrade. Agents can't install CI workflows any more: a person runs
  `scripts/install-ci-workflows.sh`, and the queue lands the PR.
- **Tested** on a disposable boxd machine, not the live runner
  (`cargo test -p aura-exec-merge-queue --lib -- --ignored
  the_systemd_check_jail`): a hostile check reaches neither the
  placeholder file, the node's home or `/proc`, `sudo`, DNS, GitHub by
  name or address, nor the Docker socket; this repository's full `build`
  and `test` checks pass inside (14,131 harness tests).
- **Choices.**
  - Its own clone rather than a bind of the node's worktree: a writable
    worktree would let a check plant a git hook the node then runs.
  - No network at all during a check rather than a GitHub address block
    (the doc's "no GitHub egress"): GitHub's ranges move and boxd's egress
    is a transparent proxy. The cost: the website's `npm ci` and the live
    Postgres suites no longer run in the queue; CI still runs them.
  - No unconfined fallback: a jail that can't run holds the queue as
    runner trouble.
  - `RestrictSUIDSGID` is left out of the check units: its filter answers
    `openat2` with `ENOSYS`, which harness tests use; `NoNewPrivileges`
    already covers set-id files.
  - Per-owner `AURA_GH_` names are deferred: every owner's members get
    the same token, so separate names would change no one's reach.
- **One App, a status only the runner posts.** Members and the runner
  mint from Aura's one App, held by aura-api (the key never reaches a
  hub or a machine). The runner's `AURA_GHQ_` token is the only one
  with Commit statuses write (`github/app.rs`, `land_permissions`;
  `github/broker/` for tokens through aura-api); a member's has
  Contents and Pull requests alone. Each target requires the status
  `aura/merge-queue` from that App, blocks force pushes and deletions,
  and has no bypass actor (`/github protect`, aura-api's
  `POST /v1/github/protect`). A commit reaches the target only after the
  queue tested it: the queue pushes the tested merge to
  `aura-merge-queue/<target>`, posts the status, then fast-forwards the
  target (`aura-exec-merge-queue` `integrate/stage.rs`). An agent machine
  can't get the runner's credentials: a machine asking for an `AURA_GHQ_`
  secret is refused (`fleet/provision.rs`). Choices:
  - A required status rather than a second App on a bypass list (the
    earlier `AURA_GITHUB_RUNNER_APP_*`, removed): a bypass list names an
    App, not a token, and a second App meant every user creating one and
    keeping its key. With no bypass actor, no identity at all updates the
    target around the queue.
  - The status is required only where the user protected the target; the
    queue stages and requires its own status only there, so an
    unprotected repository lands as before.
  - aura-api mints only while the linked GitHub account can push to the
    repository, checked on every mint, so a hub of a user who lost access
    gets nothing.
  - The runner's machine still lists the members' secret, only so a node
    older than this build (which refuses `AURA_GHQ_` names) is claimed
    until its upgrade; its token can't post the status, so on a protected
    target its landings hold until then.
  - `hub/queue_runner/tests.rs`, `repos/read_tests.rs`,
    `github/tests/permissions.rs` and the queue's `staged_status` tests
    cover it.
- **Left.** The local fallback queue (the runner off, the hub landing on
  the user's machine) pushes with the user's own GitHub login, whose
  commits lack the queue's status, so a protected target refuses them: a
  runner that is off holds merges until it is back. A Postgres the node
  starts and hands the jail over a socket would bring the live database
  suites back into the queue.
