# Cloud VM launch, rebuilt

Status: being built. Written 2026-12 against `main` at `33abc69f`.
Landed: B1 (`aura-launch` wire crate), B2 (old-path refusals explained),
B3 (`vm_launches` table and store functions), B4 (the phase machine,
its fakes and per-phase tests, and the interrupt-anywhere test), B5a (the
router in `aura-launch`), B5b (the endpoint served, dark), B6 (the client
uses it when the API offers it), B7 (sleep, wake and the sweeper), B8 (the smoke check, built and not yet
run: its run is the operator's, on the fixture account only the user can
create). B9 (the old path deleted) is built and its PR is open but not
queued: it waits for the two conditions in section 7, the 14-day log
window (about 2026-12-31 at the earliest) and a passing smoke run.
Follow-up 1 (the client phases in `managed/launch/`) and follow-up 2 (the
model checked at the first turn, not at launch) are built on B9 as stacked
draft PRs, queued only after B9 lands.
B5 is built as B5a and B5b, each small enough to
review alone.
Build phases B1 to B9 below land one at a time through the merge queue.

This folder is the design for launching a managed member VM (a channel
member or agent moved to the cloud through the signed-in Aura API fleet)
from first principles: one explicit sequence of phases, one error model,
tests for every phase, and a much smaller code path.

| Document | What it holds |
|----------|---------------|
| `README.md` (this file) | Why launch fails today, the new shape, what is deleted, version skew, build order, decisions. |
| [`phases.md`](phases.md) | Every launch phase: owner module, inputs, outputs, idempotency, failure and cleanup. |
| [`errors.md`](errors.md) | The one error model, its codes and next actions, and how each past failure maps onto it. |
| [`testing.md`](testing.md) | Unit tests per phase with a fake provider, the end-to-end launch against fakes, and the live smoke check on a disposable fixture. |

## 1. Scope

In scope: the managed member VM, from "place this agent in the cloud" to a
node that has the agent's workspace and has run a shell command, plus its
sleep, wake and destroy.

Today that path is:

- Client: `CloudHub::managed` (`crates/engine/aura-engine-cloud/src/hub/lifecycle.rs`)
  places through `hub/place/start.rs` and `hub/place/managed.rs`, which call
  `fleet/managed_start.rs`, which calls `ManagedProvider`
  (`src/managed.rs`, `src/managed/bootstrap.rs`).
- Server: `POST /v1/cloud/vms` in
  `repos/aura-api/crates/aura-api/src/routes/fleet/vms.rs` with
  `vms/slots.rs`, `vms/lifecycle.rs`, `vms/diagnostics.rs`,
  `vms/recovery.rs`, `vms/model.rs` and `fleet/bootstrap.rs`; the old
  `POST /v1/cloud/fleet` bootstrap still forwards to it (`legacy_start`).
- Database: `account_vms` (aura-db migrations 0009, 0010, 0011) and
  `vm_slot_grants` (0011).

Out of scope, each a follow-up that can reuse the phase machine later:
making the cloud hub (`cloud_hubs/making.rs`), direct org-key boxd
provisioning with snapshots (`fleet/provision.rs`, `snapshots/`), and merge
queue runner slots (`routes/fleet/managed/`).

## 2. Why launch fails today

Each reported failure traces back to one of five causes.

1. **The whole launch runs inside one serverless request.** A `bootstrap`
   request selects the image, checks names, reserves, creates from snapshot,
   polls for running (10 x 400 ms), starts the node, attaches plans, claims,
   pins the proxy port, retains the instance and enrolls recovery. aura-api
   runs on Vercel with `maxDuration: 60` (`repos/aura-api/vercel.json`); the
   client waits 120 s. Nothing records how far a launch got, so a killed
   function or a lost reply leaves an "unknown outcome" reservation and maybe
   a VM. The next launch then meets it as `namesake_exists` or
   `VM_SLOT_OCCUPIED` and needs an operator.
2. **Every server failure is the same error.** Each step returns
   `Error::Fleet`. A mutable `diagnostic.stage` string records where it
   happened, a table in `vms/diagnostics.rs` turns `(stage, cleanup)` into one
   of about 20 codes, and the client turns the code into text with a second
   table (`managed/model.rs::refusal`). A stage missing from the first table,
   a code missing from the second or a client older than the API all end as
   the generic "Cloud VM ... refused (403)" (`CloudError::FleetDenied`).
3. **One launch is three requests pinned by hand.** `select` picks a name
   and release, `bootstrap` repeats the selection and refuses with
   `VM_RELEASE_CHANGED` if it moved, and `diagnose` explains an occupied slot
   after the fact.
4. **Prerequisites are checked nowhere up front.** Migrations 0010 and
   0011, rows in `vm_slot_grants`, the API boxd key's permission to read the
   account's VMs (`GetVm`) and a ready release snapshot show up only as a
   403 deep in the launch or as a readiness 503.
5. **Cleanup can give up.** Rollback (`vms/lifecycle.rs::rollback`) runs
   once and ends in `destroy_uncertain`, `plan_cleanup_uncertain` or
   `release_uncertain`. Nothing retries it, so failed destroys leave
   machines and reservations behind. Recovery enrollment
   (`docs/managed-node-broker.md`) can only happen inside that same fresh
   bootstrap request.

### Baseline: RUS1001's occupied-primary fix

`aura/preserve-occupied-vms-e7d332c2` (commit `4cf305d3`, in flight when
this was written) narrows cause 1's symptom: a fresh launch for a different
member may now take a separately granted free ordinal beside a legacy
primary that is unenrolled. Two read-only provider lookups must agree on
the instance and labels, and the check never adopts, wakes or enrolls the
incumbent. A stale primary pin is refused as occupied. It changes
`vms/slots.rs` (`unenrolled_member`, `prior_member`), `vms.rs`
(`validate_member`), and makes `recovery::HASH` visible, with four tests in
`vms/tests/automatic.rs`.

The reserve phase below supersedes it. Its rule is the same: a provider VM
we did not record occupies its ordinal, is never adopted and never blocks a
different free ordinal. Its tests are ported to the reserve phase in B5, and
nothing in B1 to B4 touches those files.

## 3. The new shape

```mermaid
sequenceDiagram
    participant C as Client (CloudHub)
    participant A as aura-api /v1/cloud/launches
    participant L as aura-launch phases
    participant D as Postgres (vm_launches, account_vms)
    participant B as boxd
    C->>A: start {agent, install, idempotency_key, node_token_hash, protocol}
    A->>L: authorize, preflight, reserve
    L->>D: insert launch + account_vms row (one transaction)
    A-->>C: launch {id, phase, state}
    loop until ready or failed
        C->>A: advance {launch, node_token}
        A->>L: run phases for at most ~20 s
        L->>B: create / poll / exec, each with its own timeout
        L->>D: record each finished phase (compare-and-swap)
        A-->>C: launch {phase, state, retry_after, failure}
    end
    C->>C: hub registration, workspace sync, first shell command
```

**A launch is a record, advanced by short idempotent phases.** A new table
`vm_launches` (aura-db migration 0012, additive) holds one row per launch:
id, tenant, agent, install, ordinal, machine name, generation, pinned
release (build, commit, sha256, snapshot), instance id, node token hash,
phase, phase lease, failure and cleanup steps. The `account_vms`
reservation is written in the same transaction as the launch row, so old
clients and old API code keep seeing, waking and destroying machines the new
path makes.

**The client drives it.** The client starts a launch, then calls `advance`
until the launch is `ready` or `failed`. Each advance runs phases until one
returns `pending` (with a `retry_after`) or about 20 s have passed. No phase
starts unless its worst-case timeout fits the time left, so a request ends
well inside Vercel's 60 s. A phase lease (60 s, renewed before each phase; compare-and-swap on the row)
makes a concurrent or repeated advance return the current state instead of
acting twice. An expired lease, from a function that was killed, lets the
next advance re-run that phase, which is safe because every phase looks
before it acts (see `phases.md`).

**One crate owns the phases.** New crate
`repos/aura-api/crates/aura-launch`:

- `wire`: request and response types, `LaunchFailure`, codes and next
  actions, shared by server and client.
- `phases`: one module per server phase, written against two traits:
  `Provider` (the boxd calls launch needs: get, create from snapshot,
  instance, exec, start, hibernate, destroy, port pin, challenge, retain,
  plan secrets) and `LaunchStore` (the record).
- `fake`: a fake provider with fault injection and an in-memory store,
  compiled in and `#[doc(hidden)]`, used by every test layer.
- `routes`: the axum router for `/v1/cloud/launches`, generic over the
  caller extractor, `Provider` and `LaunchStore`, so the client's tests run
  the very router aura-api serves.

aura-api supplies the caller (ZID, tenant), implements `Provider` over its
boxd client and `LaunchStore` over Postgres, and mounts the router under
`routes/launch/`. aura-engine-cloud depends on aura-launch by path, as
aura-app already depends on `aura-hub-client`, for the wire types and, in
tests, to serve the router in process over the fakes.

**The client phases stay in the client.** Hub registration, workspace sync
and the first shell command need the hub's state and the project's history,
so they live in the client's launch module, built as
`crates/engine/aura-engine-cloud/src/managed/launch/` beside the B6 driver
(follow-up 1), and report through the existing boot journal
(`docs/boot-logs.md`), one `BootStage` per phase that talks to the node.

**Launch proves the machine, not the model.** The disposable model turn
(`fleet/managed_probe.rs`, `BootStage::Readiness`) leaves launch. Launch
ends when the node holds the agent's workspace and has run a shell command
in it. Model access is checked at the agent's first turn, with its own
error (`MODEL_ACCESS`), and a plan outage no longer destroys a working VM.

**What a successful launch guarantees** (as built in follow-up 2). When a
placement's launch succeeds:

- a VM runs from the release the launch pinned, at its attested domain,
  labelled for this agent, owner and install;
- its node runs the pinned build at the current node protocol and took
  this client's own node token (the claim);
- when a plan was chosen, its secrets are attached and the VM confirms
  that plan (`aura.plan`); a Gateway model or none names no plan;
- the hub records it as the agent's machine (register);
- `/workspace` holds the agent's branch at the commit the history bundle
  seeded, which the node confirmed, and the agent's record is imported
  (sync);
- a git command ran in that workspace on the node (probe);
- the API records the launch `ready` with that commit.

It does not guarantee that the model answers: no model turn runs at
launch, so an expired plan, a missing credit or a model outage cannot fail
a launch or destroy its VM.

**What the first turn reports.** Before the first turn on a machine
launched in this run of the app, the hub runs the same disposable model
task the launch used to (`hub/turn/first_turn/`), and the turn shows
"Checking model access" meanwhile. A pass is not checked again for that
launch. A model failure ends the turn, before its prompt is sent, with a
`MODEL_ACCESS` failure (phase `first_turn`), shown in the agent's chat as
the turn's error:

> The model or plan this agent uses could not be reached (access was
> denied); its VM is kept. Sign in to ZID again, then retry.

The reason is one of: access was denied (next: sign in), no model credits
are left, the plan's usage limit is reached, the model's rate limit is
reached, no model is selected, the model call failed, the model's output
limit is reached, or the model did not answer in time (60 s); all but the
first say retry. The VM, its launch and its reservation are kept, and the
next turn checks again. A fault of the node itself (its disk is full, an
HTTP error) is the node's own error, not `MODEL_ACCESS`.

## 4. What gets deleted or merged

Measured on `33abc69f`. The current launch path is about 4,500 lines
including tests; the replacement is expected at 2,500 to 3,000, most of it
tests.

**Re-measured in B9:** the deletion PR removes 3,823 lines and adds 1,611
(the 410 answer, the client's protocol check, tests ported to the launch
path and seeded legacy rows), a net cut of about 2,200 lines. The rows
below that it does not delete are listed after the table, with why.

| Today | Lines | Becomes |
|-------|------:|---------|
| One-request bootstrap: `vms.rs` (`restore`, `start_node`, `running`, `configure_node_proxy`, `legacy_start`), `vms/slots.rs` (`launch`, `check_names`, `choose`), `fleet/bootstrap.rs` | ~780 | Phases `reserve`, `create`, `boot`, `node`, `claim`, `secure` |
| Stage strings and the `(stage, cleanup)` table in `vms/diagnostics.rs`, the `Diagnose` action and `Comparison` | ~175 | `LaunchFailure`, built where the failure happens |
| `Select` action and the select/bootstrap pin (`VM_RELEASE_CHANGED`) | ~60 | The release is pinned in the launch record at `reserve` |
| Generation `Cancel` action and `lifecycle::rollback` with its four "uncertain" outcomes | ~80 | `DELETE /v1/cloud/launches/{id}` and the `cleanup` phase |
| `/v1/cloud/fleet` bootstrap forwarding and `aura-agent-*` names (`routes/fleet.rs`, `fleet/agents.rs` compatibility) | ~120 | Removed (answers 410 `UPDATE_APP`) |
| Client: `managed/bootstrap.rs`, `fleet/managed_start.rs`, the managed arm of `fleet/unkept.rs`, `StartClaim` and `cancel_managed_start` in `hub/place/start.rs`, `ManagedProvider::occupied` | ~520 | `launch/driver.rs` (start, advance, cancel) |
| Client error table `managed/model.rs::refusal` and `CloudError::{FleetDenied, VmRefused, SlotOccupied, UnconfirmedBootstrap, SelectionUnavailable}` | ~60 | `CloudError::Launch(LaunchFailure)`, shown verbatim |
| Launch-time model probe in `fleet/managed_probe.rs` and `BootStage::Readiness` at launch | ~400 | First-turn `MODEL_ACCESS` check; the probe's process code is kept only if the first turn reuses it |
| Tests for all of the above (`vms/tests*.rs`, `managed/provision_tests*`) | ~1,950 | Per-phase table tests and one end-to-end flow |

**As built (B9).** Deleted: the old bootstrap (`restore`, `start_node`,
`running`, `configure_node_proxy`, `legacy_start`, `slots::launch`,
`check_names`, `choose` and RUS1001's `unenrolled_member` and
`prior_member`), the old claim helpers in `fleet/bootstrap.rs` (only
`run_node` is left, which the launch routes use), `Diagnose` with
`Comparison`, `Select` with its pin, the generation `Cancel` and
`lifecycle::rollback`, the stages only those set from the refusal table
and `explain.rs`, `recovery::{prepare, provision}`, the `/fleet`
bootstrap forwarding, the client's `bootstrap_vms`, its receipt, select
and diagnose calls and `ManagedProvider::occupied`,
`CloudError::{SlotOccupied, UnconfirmedBootstrap, SelectionUnavailable}`,
their tests, and the legacy-startup replay (`repos/aura-api/scripts/legacy-startup.*`
and its ignored test), which replayed an old client's bootstrap.
`select`, `diagnose`, `bootstrap` and `cancel` on `/v1/cloud/vms`, and
`bootstrap` on `/v1/cloud/fleet`, answer 410 with an `UPDATE_APP`
launch failure before any account lookup or provider call, whatever
fields an old client sends. A client whose API does not answer launch
protocol 1 fails the launch with `SERVICE_NOT_READY` (the API must be
updated) and sends no `/vms` launch request.

Kept, and why:

- `fleet/agents.rs`'s `aura-agent-*` names. Legacy rows named that way
  must still be listed, woken and destroyed (section 6, which outranks
  this table). Only the launch through them is gone.
- `CloudError::{FleetDenied, VmRefused}` and the `wake`, `model` and
  `list` arms of `managed/model.rs::refusal`. Those actions stay on
  `/v1/cloud/vms` for legacy rows and for model access.
- `fleet/managed_start.rs`, `StartClaim`, `cancel_managed_start` and the
  managed arm of `fleet/unkept.rs`. They hold a managed start's claim
  gate, its unkept guard and its cancel. A cancel of a machine this run
  did not launch now fails and touches nothing. It is never a destroy by
  name. Register, sync and the probe, which ran there and in
  `hub/place/managed.rs`, moved into `managed/launch/` in follow-up 1
  (phases.md, "Client phases"), and `ready` now carries the seeded
  workspace commit.
- The launch-time model probe (`fleet/managed_probe.rs`,
  `BootStage::Readiness`). Replacing it with the first-turn
  `MODEL_ACCESS` check changes what a launch proves, so it was its own
  follow-up. Done in follow-up 2: `BootStage::Readiness`, the launch's
  `verify_slot` and the fleet's test transport are deleted; the task's
  process code moved to `hub/turn/first_turn/task.rs`, which the first
  turn reuses, and its plan-label check moved to
  `managed/launch/receipt.rs::check_plan`.

Three error mappings (server stage table, server code table, client code
table) become one struct. Two client providers' worth of special cases for
"managed" in `fleet/` become one driver.

Kept as they are: aura-db's `account_vms` and `vm_slot_grants`, the recovery
broker and its proofs (`docs/managed-node-broker.md`), the node claim
protocol (`NodeClaim`, `NODE_PROTOCOL = 2`), plan secrets
(`vms/model.rs::attach`), and the boot journal.

## 5. Version skew between client and API

The API deploys before any client that needs it, always.

- `GET /v1/cloud/launches/capabilities` answers `{"launch_protocol": 1}`.
  A client that gets 404 or an older protocol uses the old `/v1/cloud/vms`
  path, unchanged, so a new client works against an old API. From B9 the
  client has no old path: it fails the launch with `SERVICE_NOT_READY`
  (the API must be updated), which is why the API deploys first.
- The old `/v1/cloud/vms` launch actions stay until B9, so an old client
  works against a new API. From B9 they answer 410 `UPDATE_APP`, while
  list, get, wake, hibernate, destroy and model stay for every row. Machines either path makes have an `account_vms` row
  and are listed, woken and destroyed by both.
- Wire types change additively within a protocol version. Clients ignore
  unknown response fields. Requests carry `protocol`; the server accepts the
  current version and the one before.
- Every failure carries a server-written `message`, so a client older than
  the server still shows the real cause even for a code it does not know.
- B2 makes the old path's refusals carry `phase`, `message` and `next` too.
  Old clients read only `error.code` and are unaffected. The client shows
  `message` only from a body that has `phase` and `next`, so no other
  response text ever reaches the user.

## 6. Existing VMs, including EXP294's sleeping VM

No migration rewrites or deletes an `account_vms` row. A row with no launch
record (every VM made before B5) is a **legacy row**:

- it occupies its ordinal and is never counted as free;
- it is listed, woken, put to sleep and destroyed on an explicit user
  request, exactly as today;
- it is never claimed again, re-enrolled for recovery, adopted from labels
  or touched by the cleanup sweeper.

B5 and B7 each carry a test that reproduces a sleeping legacy VM and shows
a new launch, a list, a wake and the sweeper leave it as it was.

## 7. Build phases

Each line lands alone through the queue, passes CI on its own and changes
no behaviour for existing VMs. Code owners: aura-launch and aura-api server
work in `repos/aura-api`, client work in `repos/aura-harness`.

| # | Lands | Visible effect | Check |
|---|-------|----------------|-------|
| B1 | `aura-launch` crate: `wire` types, `LaunchFailure`, codes, next actions, golden JSON fixtures. Not used yet. | None | `cargo test -p aura-launch` |
| B2 | Old `/vms` refusals gain `phase`, `message`, `next` from a `LaunchFailure`; the client shows `message` when present. `/health/ready` gains an informational `launch` field (never changes its status). | Real causes instead of "refused (403)" on today's path | `cargo test -p aura-api --lib vms`, `cargo test -p aura-engine-cloud managed` |
| B3 | aura-db migration 0012 `vm_launches` and its store functions, with RLS. Unused. | None | `cargo test -p aura-db --test it launches::` |
| B4 | `aura-launch::phases` over `Provider` and `LaunchStore`, the fake provider and memory store, per-phase table tests. | None | `cargo test -p aura-launch` |
| B5a | In `aura-launch`: the `/v1/cloud/launches` router generic over a `Backend` (start, advance, ready, enroll, get, delete, capabilities), its HTTP tests over the fakes, the `LaunchStore` contract cases, and RUS1001's rules ported to `reserve`. | None | `cargo test -p aura-launch` |
| B5b | aura-api mounts the router under `routes/launch/`: callers from ZID, `Provider` over its boxd client, `LaunchStore` over aura-db, sharing `account_vms` with `/vms`; the store contract against Postgres; the legacy-row tests. | Dark: no client calls it | `cargo test -p aura-api --test it launch` |
| B6 | Client driver `managed/launch/`: the server phases through `/v1/cloud/launches` in place of the old select and bootstrap, the receipt checks of the old path, `ready` after publish, cancel through `DELETE`, and `CloudError::Launch` shown as written. Used only when capabilities answer protocol 1. Register, sync and the probe stay in the managed placement they run in today. | New launches use the new path once B5 is deployed | `cargo test -p aura-engine-cloud --lib managed::launch managed::provision_tests::launch` |
| B7 | Sleep and wake as phases on launch records, served and used by the client for machines it launched; the cleanup sweeper, run at each start; closing a launch whose reservation the old path released; legacy-row tests. | Wake reports node health; leftovers get cleaned | `cargo test -p aura-launch`, `cargo test -p aura-api --test it launches::`, `cargo test -p aura-engine-cloud --lib managed::launch` |
| B8 | `repos/aura-harness/scripts/cloud-boot-smoke.sh`, run once by an operator on the disposable fixture; the end-to-end launch with a real in-process aura-node (`cloud::hub_e2e_tests::launch`), moved here from B6. | None in CI | Operator run, output kept in the PR; `cargo test -p aura-app --lib cloud::hub_e2e_tests::launch` |
| B9 | Delete the old path (section 4). Removed actions answer 410 `UPDATE_APP`. | Smaller code; old clients told to update | Full CI |

B9 waits for two things: the API logs show no launch request below
protocol 1 for 14 days (the client sends `protocol` from B6 on, and B2 logs
requests without it), and the smoke check in B8 has passed on the deployed
API.

**B9's status (2026-12-18).** The user asked for the whole plan to be
finished, and COO2 took that as approval to build B9. Neither condition
holds yet, so B9 is built with its PR open and **not queued**:

- **The 14-day log window.** B6 merged on 2026-12-17, and the user's own
  app still calls `/v1/cloud/vms`. The window can close on about
  2026-12-31 at the earliest, and only once released clients carry B6.
- **The smoke run.** It has not run, because the disposable fixture
  account (section 9) does not exist yet.

When both hold, the PR is updated from `main` and queued. Until then the
old actions keep working on `main`.

## 8. Decisions

Each can be changed later; the alternative is named.

- **The client drives the launch with `advance`, not a server worker.**
  Vercel has no long-lived worker, and the client is waiting anyway. A cron
  that advances stale launches can be added later without changing the
  protocol. Rejected: a queue worker (new infrastructure) and one long
  request (today's failure).
- **The client supplies the node token.** It generates 32 random bytes,
  sends the hash at `start` and the token with each `advance`; the server
  stores only the hash and passes the token to the node at `claim`. A lost
  reply loses nothing, and no bearer is stored server-side. The node
  already overwrites an identical claim (`CloudNode::apply_claim`), so a
  repeated claim before `ready` is harmless. Rejected: server-generated
  token returned once (today), which a lost reply loses.
- **Model access is checked at the first turn, not at launch.** Launch
  proves machine, workspace and shell. Rejected: keeping the disposable
  model turn in launch, which tied VM survival to plan availability.
- **The server writes the user-facing message.** Clients show it verbatim
  and add a sentence for `next`. Rejected: client-side code tables, which
  lag the API.
- **Phases live in their own crate (`aura-launch`).** It is pure logic over
  two traits, so it is tested without HTTP, boxd or Postgres, and both
  workspaces share it. Rejected: keeping them in `routes/fleet/vms/`.
- **No rollout flag.** The new endpoint is dark until a client uses it,
  and the capabilities check is the switch. Rejected: a server env flag,
  one more hidden prerequisite.
- **Provider VMs we did not record occupy their ordinal and are reported,
  never adopted.** Same rule as RUS1001's fix, applied uniformly.
- **Cleanup never ends "uncertain".** It stays `cleanup_pending` and is
  retried until the instance is confirmed absent; it only ever destroys an
  instance carrying this launch's generation label.
- **Recovery enrollment becomes a re-runnable step of `secure`,** for
  machines this API launched and recorded, never for legacy rows or from
  labels, keeping `docs/managed-node-broker.md`'s rules.
- **Out of scope:** cloud hub making, direct boxd provisioning and runner
  slots (section 1).
- **The probe is the node's workspace inspection, not a new shell
  route** (follow-up 1). It runs `git status --porcelain` in the agent's
  workspace through the node's authenticated `/v1/workspace/work`, the
  route the hub already uses to check unsaved work. Rejected: a new node
  exec route, one more way into the machine; boxd exec, which only the
  API holds for managed machines.
- **The first-turn check reuses the launch's disposable model task**
  (follow-up 2): a disabled process with a fixed prompt, triggered once
  and removed, bounded at 60 s. Its failure codes are the node's fixed
  terminal codes, so the reason is exact and no provider text is shown.
  Rejected: reading the real turn's failure, which waits up to the turn's
  timeout and depends on the node's error text; skipping the check, which
  leaves a turn that cannot reach its model as a silent stall.
- **Only machines launched in this run are checked** (follow-up 2). The
  flag is on the launch the provider keeps in memory. A machine adopted
  from an earlier run of the app has no launch here; its turns run as
  before and fail with the node's own model error. Rejected: a persisted
  flag, one more record to keep in step.
- **A cleanup that fails after the model answered does not fail the first
  turn** (follow-up 2). A disposable task left on the node is disabled and
  harmless; it is logged. At launch it used to discard the VM.
- **The plan-label check is part of the receipt** (follow-up 2). It lives
  in `managed/launch/receipt.rs` and runs while the start's unkept guard
  is armed, so a VM that does not confirm the selected plan is cancelled
  as before, with the same error. Rejected: checking it inside the
  receipt's own validation, which leaves an unverified launch for support
  instead of cancelling it.
- **The fleet keeps the register write** (follow-up 1). The rule (same
  instance reused, another a `HUB_STATE_CONFLICT`) lives in
  `managed/launch/register.rs`; the entry and its rows are still written
  by the fleet, which its invariants name as their only writer. Rejected:
  opening the fleet's entries to the launch module.
- **B9 is built ahead of its conditions and held open, not queued.**
  The user's "finish the entire plan" counts as approval to build it.
  Landing still waits for the log window and the smoke run (section 7),
  because an app older than B6 cannot launch once it merges. Rejected:
  landing on approval alone, which would cut off clients still on the old
  path.
- **`aura-agent-*` compatibility stays after B9.** Legacy rows with those
  names are still listed, woken and destroyed (section 6). Only the launch
  through them is retired. Rejected: removing it with the launch, which
  would strand those machines.

## 9. What only the user can do

- Create the disposable fixture account the smoke check runs against
  (`testing.md`, section 5): a ZID account in its own org with one slot
  grant and nothing else on it.
- Approve the B9 deletion once its two conditions hold. It is built and
  approved to build (section 7), and its PR waits unqueued for them.
