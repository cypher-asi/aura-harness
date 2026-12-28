# Launch phases

Part of the [cloud VM launch rebuild](README.md). Each phase below has one
owner module, named inputs and outputs, a rule that makes it safe to run
again, and a defined failure with its cleanup. Error codes are defined in
[`errors.md`](errors.md); tests in [`testing.md`](testing.md).

## The sequence

```mermaid
stateDiagram-v2
    [*] --> authorize
    authorize --> preflight
    preflight --> reserve
    reserve --> create
    create --> boot
    boot --> boot: pending (retry_after)
    boot --> node
    node --> plans
    plans --> claim
    claim --> secure
    secure --> ready_server: server phases done
    ready_server --> register
    register --> sync
    sync --> probe
    probe --> ready
    ready --> sleeping: sleep
    sleeping --> waking: wake
    waking --> ready: healthy node
    waking --> sleeping: sleep, timeout or refusal
    authorize --> refused
    preflight --> refused
    reserve --> refused
    create --> cleanup: failure
    boot --> cleanup: failure or deadline
    node --> cleanup
    plans --> cleanup
    claim --> cleanup
    secure --> cleanup
    register --> cleanup: client cancels (DELETE)
    sync --> cleanup: client cancels (DELETE)
    probe --> cleanup: client cancels (DELETE)
    ready --> cleanup: user destroys
    cleanup --> cleanup: pending, retried
    cleanup --> failed: instance confirmed absent, reservation released
    refused --> [*]
    failed --> [*]
```

`refused` means nothing was created or reserved, so there is nothing to
clean. `failed` means a reservation or a VM existed and both are now
confirmed gone. A launch only reaches `failed` through `cleanup`.

The server phases (authorize to secure) run inside `start` and `advance`
requests in aura-api. The serving hub can be remote or on a desktop.
The diagram shows the target client ordering for B9. The current ordering
is described under [Client phases](#client-phases). Sleep, wake and
cleanup run on the server at the hub's request.

## Rules every phase follows

- **Look before acting.** A phase first reads the state it would produce
  (from the record, the provider or the node). If that state is already
  there, it records success and moves on. This is what makes a re-run after
  a lost reply or a killed function safe.
- **One record write per phase.** A phase ends with one compare-and-swap on
  the launch row. The expected phase and active lease must match. On a
  lost write the driver reads back the current state. Operations such as
  claim renewal that require proof of a new write fail closed.
- **Bounded time.** Every provider or node call has its own timeout, listed
  per phase. An advance starts a phase only if that phase's worst case fits
  in the request's remaining budget (20 s to start new work, 55 s hard).
- **Failures are built where they happen.** A phase returns
  `LaunchFailure { phase, code, message, next, cleanup }`; nothing is
  translated afterwards.
- **Verify machine identity.** The API checks privacy, isolation, name
  and immutable provider ID before accepting a VM. The launch matches
  user, role, managed image, owner, install, agent, release, build, commit
  and generation against the reservation. The store rejects a change of
  instance ID once recorded. A worker resuming node, plans, claim or secure
  without a boot observation in this request rechecks the live VM and
  domain with a five-second read inside the phase budget.
- **Secrets stay out of records and logs.** The record holds hashes
  (node token, recovery secret); provider text never reaches a message.
- **Unanswered calls are tried again, refusals are not.** A provider call
  that timed out or lost its connection may have taken effect, so the
  phase answers `pending` (`retry_after: 2`) and the next advance looks
  again; after 3 unanswered calls in a row the phase fails. A refusal
  (`PermissionDenied`, `ResourceExhausted`, ...) fails the phase at once.
- **One lease per bounded request.** The API acts on the current row
  returned by lease acquisition. It takes one 60 s lease for the entire
  advance, releases it on success and error, and rejects expired writes.
  If the request dies before release, the lease expires on its own.

Built in `repos/aura-api/crates/aura-launch/src/phases/` (B4): `start`
runs authorize, preflight and reserve; `advance` runs the rest under the
lease; `cancel` and `mark_ready` serve `DELETE` and `.../ready`.

## The launch record

`vm_launches` (aura-db migration 0012, tenant RLS like `account_vms`;
store functions in `aura-db/src/launches.rs`):

| Column | Set by | Meaning |
|--------|--------|---------|
| `id` (uuid), `org_id`, `user_id` | reserve | The launch and its tenant. |
| `idempotency_key` | reserve | Client-chosen; unique per user. A repeated `start` returns the same launch. |
| `member`, `install` | reserve | The agent and install it is for. One open launch per `(user_id, member)`. |
| `ordinal`, `machine`, `generation` | reserve | Same values as the `account_vms` row written with it. |
| `node_token_hash` | reserve | BLAKE3 of the client's node token. |
| `instance` | create | The provider's immutable instance id; never cleared. |
| `phase`, `state` | every phase | `phase` is the next phase to run, or the last one run once the launch stopped; `state` is `running`, `pending`, `ready_server`, `ready`, `sleeping`, `cleanup_pending`, `failed` or `refused`. |
| `lease_owner`, `lease_until_ms` | every advance | One 60 s lease covers the request. Times use the caller's clock in ms. Giving it back clears the owner and keeps the time, which dates the launch's last activity for the sweeper. |
| `body` (JSON text) | every phase | Written by aura-api, never a secret: the pinned release (build, commit, sha256, snapshot), the plan's provider, phase progress (boot start, domain, claim answer, secure sub-steps), the `LaunchFailure` the user saw, and each cleanup step and whether it is confirmed. |
| `created_at`, `updated_at` | store | Timestamps. |

The columns the store queries or constrains are columns; the rest is one
JSON body, as aura-db's driver has no JSON type and nothing filters on it.
An `account_vms` row whose generation has no launch is a legacy row
(`launch_generations`).

## Server phases

Owner paths are in `repos/aura-api/crates/aura-launch/src/phases/` unless
stated. Timeouts are per call.

### 1. authorize

- **Owner** is `phases/authorize.rs`. The API resolves the caller in
  `routes/launch/` for every request.
- **Identity** requires a ZID sign-in under ten minutes old for device
  spending or a current signed hub grant with `hub:agent-launch`. The API
  checks the live grant, tenant, key and private hub on delegated requests.
- **VM spending** requires an operator-issued slot grant or write access
  to the linked GitHub project. The API checks at reservation, again on
  an advance that can allocate a VM, and on wake. On advance, the leased
  record decides whether creation is possible. Polling an allocated VM,
  sleep and cleanup can continue after spending permission expires.
- **On failure:** `SIGN_IN_REQUIRED` (`next: sign_in`), `ACCESS_DENIED`
  naming which rule refused (no slot grant and not a writer of the linked
  project, or no grant and no GitHub link), `ACCESS_UNAVAILABLE` when the
  grants or GitHub could not be read (`next: retry`). Nothing to clean.

### 2. preflight

- **Owner:** `phases/preflight.rs`.
- **Inputs:** database schema version, boxd configuration, the selected
  release (`images::selected`), snapshot readiness (`boxd.ready`), one
  read-only provider call for the account's primary name (proves the API
  key may read the account's VMs).
- **Outputs:** the pinned release; no writes.
- **Idempotency:** read only. Timeouts: 5 s per call.
- **On failure:** `SERVICE_NOT_READY` naming the missing prerequisite:
  "database schema is at 12, launch needs 13", "no cloud release is
  approved for this account", "release snapshot `<name>` is not ready",
  "the API's boxd key may not read this account's VMs (GetVm denied)".
  `next: retry_after` for a snapshot still building, `contact_support`
  otherwise. Nothing to clean.
- The same checks back the informational `launch` field on `/health/ready`
  (B2). They never change readiness status.

### 3. reserve

- **Owner:** `phases/reserve.rs`; store function `reserve_launch` in aura-db.
- **Inputs:** member, install, idempotency key, node token hash, plan,
  pinned release; the tenant's `account_vms` rows; one provider `get` per
  candidate name without a row.
- **Outputs:** the launch row and its `account_vms` row, written in one
  transaction; `ordinal`, `machine`, `generation` (32 random bytes). The
  launch is dated at reserve (`lease_until_ms`, no owner), so another
  member's start does not sweep it until it has been idle for
  `ABANDONED_MS`.
- **Idempotency.** A retry uses the same key and node token. Both lookup
  and a racing reservation can return an existing launch. The member,
  install, plan choice and token hash must match before the client can
  resume it. An unrelated attempt cannot take ownership by member name.
- **Legacy rows without a member** (machines reserved before members
  were recorded) are identified by their machine's `aura.agent` label,
  read only and never adopted: the requesting member's own is
  `MEMBER_ALREADY_PLACED`; one whose owner cannot be read blocks placement
  with `CAPACITY_EXHAUSTED` (`next: contact_support`), since a second
  machine for its member must not be made (RUS1001's rule).
- **Slot rule:** a user has no fixed number of slots. Candidates are every
  ordinal from 0 up to `LAST_ORDINAL` (32767, the `smallint` column), in
  order, with no grant needed (migration 0013 lifted the 63 ceiling). An
  ordinal is free only when it has no `account_vms` row **and** the
  provider has no VM by its name, so a name a destroyed machine left is
  used again before a new one. A provider VM without a row occupies its
  ordinal, is reported and is never adopted (RUS1001's rule); the scan
  moves past it, at most `MAX_UNRESERVED` (4) of them per start, then
  answers `CAPACITY_EXHAUSTED` listing them. A member that already has a row is not given a second.
- **On failure:** `MEMBER_ALREADY_PLACED` naming the VM and its state
  (`next: none`; wake it instead). `CAPACITY_EXHAUSTED` only for a legacy
  machine whose member cannot be read, or if every ordinal were taken,
  listing what occupies them (`next: contact_support`; no grant adds
  room). A lost race returns `SLOT_CONTENDED` (`next: retry`). Nothing to
  clean: the transaction either committed or did not.

### 4. create (or reuse)

- **Owner:** `phases/create.rs`.
- **Inputs:** machine name, labels (user, role `agent`, `aura.managed`,
  owner, install, agent, release, build, commit, generation, plan binding),
  size `2x8`, snapshot.
- **Outputs:** `instance` in the record.
- **Retries** first look up the machine by name. A matching allocation
  can be adopted after an interrupted create. A conflicting identity
  returns `SLOT_CONFLICT`. Only an absent VM permits a create from the
  snapshot, with a 30-second timeout.
- **On failure:** `PROVIDER_REFUSED` (permission, quota, bad request, with
  the provider's status code name), `PROVIDER_UNAVAILABLE` (timeout,
  transport). A create whose result is unknown is followed by the `get`
  rule on the next advance, not by a second create. Then `cleanup`.

### 5. boot

- **Owner:** `phases/boot.rs`.
- **Inputs:** instance id.
- **Outputs:** the VM is `running` with its attested domain
  (`<name>.boxd.sh`).
- **Idempotency:** a read-only poll. Not yet running returns `pending` with
  `retry_after: 2s`; the client advances again. Deadline 5 minutes from
  `create`, kept in the record, so a slow boot no longer fails after 4 s.
- **On failure:** `BOOT_TIMEOUT` with the last status seen, or
  `SLOT_CONFLICT` if the name now resolves to another instance. Then
  `cleanup`.

### 6. node

- **Owner:** `phases/node.rs`; the start script stays
  `bootstrap::run_node` with the release sha256 check.
- **Inputs:** instance id, release sha256.
- **Outputs:** the node answers `GET /health` on the VM.
- **Idempotency:** first exec a health check (`curl /health`, 3 s). If it
  answers, skip the start. Otherwise exec the start script (20 s).
- **On failure:** `NODE_START_FAILED` with the exit code and the last 20
  masked lines of `/var/lib/aura/node.log`, or `RELEASE_MISMATCH` when the
  binary's digest differs from the pinned release. Then `cleanup`.

### 7. plans

- **Owner:** `phases/plans.rs` over today's `vms/model.rs::attach`.
- **Inputs:** the plan recorded at reserve, if any.
- **Outputs:** the plan secret registered and attached to the instance.
- **Idempotency:** upsert by secret name; attach skips an attached secret.
  No plan: skipped.
- **On failure:** `PLAN_SETUP_FAILED` naming the plan provider, `next:
  retry` or `sign_in` (reconnect the plan). Then `cleanup`.

### 8. claim

- **Owner:** `phases/claim.rs` over `bootstrap::claim` and
  `bootstrap::checked`.
- **Inputs:** node token from the advance request (its hash must equal
  `node_token_hash`), owner, public URL, plans, a server-generated mesh
  token.
- **Outputs:** the validated `NodeClaimed` (node id, build, port 8080,
  protocol 2, sealed 0), recorded.
- **Idempotency:** the node's `CloudNode::apply_claim` overwrites the
  claim with identical values, so a re-run before `ready_server` is
  harmless. A claim is never re-run after `secure` has finished.
- **On failure:** `CLAIM_REJECTED` with the field that differed (node id,
  build, port, protocol, sealed, or `receipt` for an unreadable answer),
  `NODE_UNREACHABLE` after 3 unanswered claims. Then `cleanup`.
- **A wrong node token** is refused before any phase runs:
  `NODE_TOKEN_MISMATCH` (`next: none`, a client bug), and the launch is left
  as it was. A request that is wrong does not undo the launch.

### 9. secure

- **Owner:** `phases/secure.rs`.
- **Inputs:** instance id; the recovery seed configuration when the tenant
  and member are enrolled (`docs/managed-node-broker.md`).
- **Outputs:** proxy port pinned to 8080, browser challenge off, instance
  retained, recovery assignment attached when enrolled. State
  `ready_server`; the response carries the machine view.
- **Idempotency:** each setter is idempotent; each sub-step is recorded.
  Recovery enrollment runs only for an instance this launch created and
  recorded, so it may be re-run, or run later through `POST
  .../{id}/enroll`, without breaking the broker's rule that labels and
  legacy machines never authorize recovery. The broker binds enrollment to
  the node token's hash, so the advance (and `.../enroll`) carries the
  token; it is passed through, never stored. The recovery label is set at
  `create` (`Provider::recovery_labels`) only for a configured member.
- **The recovery bearer** (B5b): the old path draws a random bearer in its
  one bootstrap request and can enroll only there. A launch's bearer is
  derived per generation from aura-api's hub signing key (`HubSigner`, a
  signature over a fixed purpose and the generation, hashed), so a re-run
  finds the same bearer without storing it and it stays independent of
  the client. Without a signing key no machine is labelled, so none is
  enrolled. `routes/fleet/vms/recovery/launched.rs`.
- **On failure:** `SECURE_FAILED` naming the sub-step. Then `cleanup`.

## Client phases

The current driver lives in `aura-engine-cloud/src/managed/launch/`.
It uses one bounded loop for start, advance, ready and cancellation.
Each loop stops after ten minutes, 240 calls or three consecutive missing
replies. Requests keep the original key or launch ID. A typed refusal ends
the loop immediately. A response naming a different launch is invalid.

The hub verifies its token with an advance even if an older server
returned a ready machine on start. It checks the machine receipt, probes
the node and selected model, and sends `ready` with the release commit.
If acknowledgements are lost, it reads the same launch by ID. Only a
confirmed matching `ready` allows publication. An ambiguous result retains
the VM for reconciliation. Dropping the start before publication cancels
only its verified allocation. Workspace seeding follows publication.
The target B9 phases below move that seeding and the shell probe into
the driver.

### 10. register (hub registration)

- **Owner:** `launch/register.rs`, replacing `fleet/managed_start.rs::publish_managed`.
- **Inputs:** the machine view, node token, `NodeClaimed`.
- **Outputs:** the fleet entry (`VmState::Ready`), its ledger rows and the
  placement ledger entry.
- **Idempotency:** keyed by agent; an entry for the same instance is
  reused, one for another instance is a `HUB_STATE_CONFLICT`.
- **On failure:** the client calls `DELETE /v1/cloud/launches/{id}`, which
  runs `cleanup`, and reports the failure with phase `register`.

### 11. sync (workspace sync)

- **Owner:** `launch/sync.rs`, moved from `hub/place/managed.rs::seed_managed`.
- **Inputs:** the history bundle (`HistoryBundle`) and branch, the agent's
  record.
- **Outputs:** `/workspace` on the agent's branch; the record imported.
- **Idempotency:** the bundle upload is keyed by digest; record import
  appends from the node's head sequence, so a repeated import adds nothing.
- **On failure:** `WORKSPACE_SYNC_FAILED` naming the step (upload, unpack,
  checkout, import) and the node's error. Cancel as in register.

### 12. probe (first shell command)

- **Owner:** `launch/probe.rs`.
- **Inputs:** node token, the commit the sync seeded.
- **Outputs:** state `ready` (recorded on the server with `POST
  .../{id}/ready`).
- **Idempotency:** read only: `git -C /workspace rev-parse HEAD` through
  the node's process API must print the seeded commit.
- **On failure:** `SHELL_PROBE_FAILED` with the command, exit code and
  masked output tail. Cancel as in register.

## Lifecycle phases

### 13. sleep and wake

The API serves `POST .../{id}/sleep` and `.../wake` in
`phases/lifecycle.rs`. Both require exclusive ownership of the launch.
A competing power change or claim returns a retryable error. Each power
request reads the current instance before acting. An explicit sleep can
supersede a pending wake, even if the launch still records an older sleep.

Wake records `pending` in phase `wake`. The client advances that launch
until the node answers its health check, with a three-minute server
deadline. After a lost wake response, the client reads the same launch once
and resumes only a pending wake. It never repeats the power request.
Failure leaves the machine and reservation in place with the reason
recorded. An app that did not launch the machine in this session uses
`/v1/cloud/vms` for power operations on the same reservation.

An explicit move to an existing placement waits for the same machine to
wake and authenticate. Startup inventory checks leave sleepers alone.
The fleet reports stopped guests as hibernated, so a managed stop clears
the cached claim even if its token has time left. Powering on an unclaimed
guest moves the client to `claiming`. Only a verified receipt makes it ready.

### 13a. claim again

- **Owner:** `phases/lifecycle.rs::reclaim`, served as `POST
  /v1/cloud/launches/claim` with
  `{protocol, agent, expected_generation, node_token}`.
- **Why:** the app keeps a node's token in memory only, and a managed slot
  gives it no shell to run the node's claim command. Without this, an app
  that restarted, or whose claim ran out, holds no token the node takes and
  never reaches the member again. The app asks when it has no token for a
  machine, and again after twenty hours.
- **Inputs:** the member (the launch is its open one, so a restarted app
  needs neither the launch id nor the first token) and a token the app
  draws. The token goes to the node and is never recorded; the hash the
  launch started with stays, since a wake's advance still carries that
  token.
- **Checks.** The current hub sends the 64-hex generation from the
  machine it knows. The server verifies it under lease before rotating a
  token. Recovery during a pending wake requires the generation and a
  successful health check and claim. This lets a restarted hub finish a
  wake after losing the original token. Older clients may omit generation
  only for an already placed machine outside a pending wake. The hub
  checks the domain, immutable labels, node identity and pinned build.
  The provider must have the recorded instance and generation running. A
  restarted app may have woken a machine through `/v1/cloud/vms` while
  its launch still says `sleeping`. Before asking for a claim the client
  waits up to 25 seconds for the slot's HTTPS `/health` to return JSON
  with `status` equal to `ok`. This request sends no credentials and
  follows no redirects. Under its exclusive lease the server checks the
  local claim socket and loopback health on every eligible launch.
  Only fresh launches require the systemd unit, since older nodes can
  run without it. The server allows up to 15 seconds for that
  check, revalidates the launch and instance, then runs the claim once.
  The server validates the node's answer as in phase 8 and records it.
- **On failure:** nothing is destroyed or changed. `LAUNCH_NOT_FOUND` for a
  member with no launched machine, `SLOT_CONFLICT` for a machine that is
  not the launch's, `NODE_UNREACHABLE` when it is not running or its node
  did not answer, `CLAIM_REJECTED` for an answer that is not this node's.
- **Life of a claim:** one day, at launch and here (`CLAIM_LIFE_SECS` in
  aura-api's `routes/launch/node.rs`), the life the app's fleet counts on
  (`NODE_TOKEN_LIFE`). It was one hour at launch, with nothing to renew
  it: every launched machine lost its app an hour after it started.

### 14. cleanup

- **Owner:** `phases/cleanup.rs`.
- **Trigger:** a failed server phase, a client `DELETE`, a user destroy,
  or the sweeper finding a launch whose lease expired 10 minutes ago in a
  non-terminal phase.
- **Steps, each recorded:** remove plan secrets; destroy the recorded
  instance (only if it carries this generation); confirm with `get` that
  the instance is absent; release the `account_vms` row by generation;
  mark the launch `failed`.
- **Idempotency:** a confirmed step is skipped; destroy of an absent
  instance is success.
- **On failure.** The launch stays `cleanup_pending`. The server names
  outstanding steps and requests another check in 30 seconds. A caller
  cancelling a launch repeats `DELETE` on the same ID. This prevents an
  accidental advance of an earlier phase while a different request holds
  the lease. A failure during launch retains its cause and cleanup state.
- **Never:** destroy a legacy row's VM unless the user asked to destroy
  that machine, or destroy a VM without this launch's generation label.
- **The sweeper runs on a tenant's own start.** It selects up to two
  candidates and starts cleanup only during the first ten seconds. Lease
  acquisition atomically rechecks the 10-minute inactivity cutoff. Fresh
  progress invalidates a prior selection. Under lease the sweeper only
  acts on `running`, `pending` or `cleanup_pending` launches. It skips
  wake operations and legacy rows. A launch in `ready_server` may already
  have a client using its machine. Normal sweeps skip the requesting
  member. If a restarted client lost its token and uses a fresh key, the
  same cutoff and lease checks can retire that member's unpublished
  attempt. A matching retry always resumes. The entire start request,
  including legacy reads and cleanup, has a 55-second budget.
- **A launch whose reservation is gone** (the old path destroyed its
  machine) is closed by the member's next start, recorded `failed` with
  nothing left, so the start makes a new launch instead of resuming a
  machine that no longer exists.

## Request budget, worked through

An `advance` starts phases while under 20 s and stops before any phase
whose worst case would pass 55 s:

| Phase | Worst case |
|-------|-----------:|
| create (lookup + create) | 35 s |
| boot (one poll) | 5 s |
| node (health + start) | 23 s |
| plans | 10 s |
| claim | 5 s |
| secure (four calls) | 20 s |
| wake (lookup + node health) | 20 s |
| cleanup (plan removal, lookup, destroy, verification) | 40 s |

At 19 s the driver can still start create (19 + 35 = 54 s). It must
defer cleanup (19 + 40 = 59 s). At 20 s it starts no new phase. The next
request resumes from the committed row with `retry_after` set to zero.
One lease covers this whole sequence. Its expiry also fences a late write
if the transport or store stalls.
