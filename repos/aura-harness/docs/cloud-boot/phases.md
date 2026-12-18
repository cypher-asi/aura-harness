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
    sleeping --> ready: wake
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
requests in aura-api. The client phases (register, sync, probe) run in the
desktop hub after the server says `ready_server`. Sleep, wake and cleanup
are server phases the client asks for.

## Rules every phase follows

- **Look before acting.** A phase first reads the state it would produce
  (from the record, the provider or the node). If that state is already
  there, it records success and moves on. This is what makes a re-run after
  a lost reply or a killed function safe.
- **One record write per phase.** A phase ends with one compare-and-swap on
  the launch row: `phase = current AND lease = mine`. A lost swap means
  another request owns the launch; the phase returns the row as it is.
- **Bounded time.** Every provider or node call has its own timeout, listed
  per phase. An advance starts a phase only if that phase's worst case fits
  in the request's remaining budget (20 s to start new work, 55 s hard).
- **Failures are built where they happen.** A phase returns
  `LaunchFailure { phase, code, message, next, cleanup }`; nothing is
  translated afterwards.
- **Only this launch's machine is touched.** Every provider mutation names
  the instance id recorded at `create`, and checks the VM carries this
  launch's `aura.generation` label first. Name alone never authorizes a
  mutation.
- **Secrets stay out of records and logs.** The record holds hashes
  (node token, recovery secret); provider text never reaches a message.
- **Unanswered calls are tried again, refusals are not.** A provider call
  that timed out or lost its connection may have taken effect, so the
  phase answers `pending` (`retry_after: 2`) and the next advance looks
  again; after 3 unanswered calls in a row the phase fails. A refusal
  (`PermissionDenied`, `ResourceExhausted`, ...) fails the phase at once.
- **The lease outlives any phase.** An advance takes a 60 s lease and
  renews it before each phase, so no phase runs past its lease; a request
  whose lease ran out can no longer write.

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
| `lease_owner`, `lease_until_ms` | every advance | The 60 s phase lease, renewed before each phase, in ms of the caller's clock. Giving it back clears the owner and keeps the time, which dates the launch's last activity for the sweeper. |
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

- **Owner:** `phases/authorize.rs`; aura-api supplies the caller through
  `routes/launch/mod.rs`.
- **Inputs:** ZID caller (fresh sign-in, under 10 minutes), tenant from
  `accounts.find`, the VM allowlist, the GitHub project writer check (today
  `vms.rs::writer`).
- **Outputs:** an `Authorized { tenant, owner }` value; no writes.
- **Idempotency:** pure read.
- **On failure:** `SIGN_IN_REQUIRED` (`next: sign_in`), `ACCESS_DENIED`
  naming which rule refused (not on the allowlist and not a writer of the
  linked project, or no GitHub link), `ACCESS_UNAVAILABLE` when GitHub could
  not be asked (`next: retry`). Nothing to clean.

### 2. preflight

- **Owner:** `phases/preflight.rs`.
- **Inputs:** database schema version, boxd configuration, the selected
  release (`images::selected`), snapshot readiness (`boxd.ready`), one
  read-only provider call for the account's primary name (proves the API
  key may read the account's VMs).
- **Outputs:** the pinned release; no writes.
- **Idempotency:** read only. Timeouts: 5 s per call.
- **On failure:** `SERVICE_NOT_READY` naming the missing prerequisite:
  "database schema is at 11, launch needs 12", "no cloud release is
  approved for this account", "release snapshot `<name>` is not ready",
  "the API's boxd key may not read this account's VMs (GetVm denied)".
  `next: retry_after` for a snapshot still building, `contact_support`
  otherwise. Nothing to clean.
- The same checks back the informational `launch` field on `/health/ready`
  (B2). They never change readiness status.

### 3. reserve

- **Owner:** `phases/reserve.rs`; store function `reserve_launch` in aura-db.
- **Inputs:** member, install, idempotency key, node token hash, plan,
  pinned release; the tenant's `account_vms` rows and `vm_slot_grants`; one
  provider `get` per candidate name.
- **Outputs:** the launch row and its `account_vms` row, written in one
  transaction; `ordinal`, `machine`, `generation` (32 random bytes).
- **Idempotency:** the idempotency key returns the existing launch. A
  second open launch for the same member returns that launch rather than
  making another. The unique constraints of migration 0011 still fence
  ordinals and members across tenants.
- **Legacy rows without a member** (machines reserved before members
  were recorded) are identified by their machine's `aura.agent` label,
  read only and never adopted: the requesting member's own is
  `MEMBER_ALREADY_PLACED`; one whose owner cannot be read blocks every
  slot with `CAPACITY_EXHAUSTED` (`next: contact_support`), since a second
  machine for its member must not be made (RUS1001's rule).
- **Slot rule:** candidates are ordinal 0 then each granted ordinal, in
  order. An ordinal is free only when it has no `account_vms` row **and**
  the provider has no VM by its name. A provider VM without a row occupies
  its ordinal, is reported and is never adopted (RUS1001's rule, applied to
  every ordinal). A member that already has a row is not given a second.
- **On failure:** `MEMBER_ALREADY_PLACED` naming the VM and its state
  (`next: none`; wake it instead). `CAPACITY_EXHAUSTED` listing every
  occupied ordinal with what occupies it (a sleeping or running member and
  which, a provider VM with no reservation, a launch still running) and
  whether the account has any extra grants (`next: ask_admin`, or
  `contact_support` when a provider VM has no reservation). A lost race
  returns `SLOT_CONTENDED` (`next: retry`). Nothing to clean: the
  transaction either committed or did not.

### 4. create (or reuse)

- **Owner:** `phases/create.rs`.
- **Inputs:** machine name, labels (user, role `agent`, `aura.managed`,
  owner, install, agent, release, build, commit, generation, plan binding),
  size `2x8`, snapshot.
- **Outputs:** `instance` in the record.
- **Idempotency:** first `get` the name. Our generation label: adopt it and
  record its instance (a previous advance created it and died). No VM:
  create from the snapshot. Any other VM: `SLOT_CONFLICT`. Timeout 30 s.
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

Owner paths are in
`repos/aura-harness/crates/engine/aura-engine-cloud/src/managed/launch/`,
beside the client driver of the server phases. They run after
`ready_server`, sync and the probe each as one boot journal stage.

**As built (follow-up 1, after B9).** B6 left register, sync and the probe
in the managed placement (`fleet/managed_start.rs`, `hub/place/managed.rs`)
and sent `ready` with the release commit (`aura.commit`). They now live
in `managed/launch/` and run in this order:

1. The server phases (`launch()`, B6), under the fleet's claim gate.
2. `register`, under the same gate, in `fleet/managed_start.rs`.
3. `sync`, then `probe`, then `ready` (`client.rs::finish_launch`), called
   by the placement once its history bundle is ready
   (`hub/place/start.rs::seed_start`).

`ready` is sent only after the probe passed, and carries the commit the
workspace was seeded at, from the history bundle. A failed register, sync
or probe sends no `ready`; the placement's rollback cancels the launch
(`DELETE`, advanced until cleanup confirms it gone), as before. The
sweeper never touches a launch past `ready_server`, so the time between
the server phases and `ready` is safe.

### 10. register (hub registration)

- **Owner:** `managed/launch/register.rs` for the rule;
  `fleet/launched.rs::register_launched` for the write. The fleet stays the
  only writer of fleet entries and their ledger rows (`fleet/mod.rs`,
  invariants), so the launch module decides what may be written and the
  fleet writes it, under one lock.
- **Inputs:** the launch's `BootstrappedAgent`: the machine, its node token
  and `NodeClaimed`.
- **Outputs:** the fleet entry (`VmState::Ready`, claimed with the
  launch's token) and its `created` and `claimed` ledger rows. The
  placement ledger entry is written later by the placement's commit, as for
  every other placement.
- **Idempotency:** keyed by agent; an entry for the same instance (id,
  name and generation) is reused as it is, one for another instance is a
  `HUB_STATE_CONFLICT`, and nothing changes.
- **On failure:** the launch is cancelled (`DELETE /v1/cloud/launches/{id}`,
  through the start's unkept guard), and the failure is reported with phase
  `register`.
- **No boot stage of its own:** it is an in-memory write between the
  `Create` stage that ends the server phases and the placement's sync.

### 11. sync (workspace sync)

- **Owner:** `managed/launch/sync.rs`, moved from
  `hub/place/managed.rs::seed_managed`; the upload is
  `managed/launch/sync/upload.rs`, moved from `hub/place/managed/upload.rs`
  with its tests.
- **Inputs:** the history bundle (`HistoryBundle`) and branch, the agent's
  record.
- **Outputs:** `/workspace` on the agent's branch; the record imported.
  Shown as the `SyncFiles` and `ImportRecord` stages.
- **Idempotency:** the bundle upload is keyed by digest; record import
  appends from the node's head sequence, so a repeated import adds nothing.
- **On failure:** `WORKSPACE_SYNC_FAILED` naming the step and the node's
  fixed failure text, masked. The client knows two steps, `upload` and
  `import`: the node unpacks and checks out inside the upload and answers
  only whether it took the commit, so `unpack` and `checkout` are reported
  as `upload`. An enrolled slot (`aura.recovery`) seeded from a project
  other than the verified recovery project is refused before the upload
  with the same sign-in error as before. Cancel as in register.

### 12. probe (first shell command)

- **Owner:** `managed/launch/probe.rs`.
- **Inputs:** the node token and the agent.
- **Outputs:** state `ready` (recorded on the server with `POST
  .../{id}/ready`, carrying the seeded commit). Shown as the `Probe` stage
  ("Checking the agent's workspace").
- **What runs:** a managed node offers the hub no shell: boxd exec is the
  API's, and the node's terminal listens on loopback only. The probe is
  the node's authenticated, read-only workspace inspection (`POST
  /v1/workspace/work`, `Inspect`), which runs `git status --porcelain` in
  `/workspace` for this member. It answers only when the workspace is a
  checkout of its own (`.git` a real directory) and the node hosts this
  member, which the import makes it. The seeded commit is already
  confirmed by the node's receipt of the upload (`x-aura-commit`), so the
  probe does not print it again.
- **Idempotency:** read only.
- **On failure:** `SHELL_PROBE_FAILED` with the command and the node's
  masked failure text; the exit code is reported as "did not finish",
  because the node does not return it. Cancel as in register.

## First turn (model access)

Not a launch phase: launch ends at `ready` without running a model turn
(README section 3, "What a successful launch guarantees").

- **Owner:** `hub/turn/first_turn/` (`mod.rs` for when and what it
  reports, `task.rs` for the disposable task, moved from
  `fleet/managed_probe.rs`); the flag of which launches are checked is
  `managed/launch/model_check.rs`.
- **When:** in `CloudHub::run_turn`, once the node is awake and the work
  guard is held, before the prompt is sent, for a machine this provider
  launched in this run of the app whose check has not passed yet. The
  turn's stream shows "Checking model access".
- **What runs:** a disabled process with a fixed prompt and the turn's
  model, triggered once (with its own Gateway grant from the API for a
  Gateway model, on the trigger only), polled until its run ends within
  60 s, then removed.
- **Idempotency:** a pass is recorded on the launch and never run again;
  a failure is not recorded, so the next turn checks again. The task is
  removed either way; a failed removal is only logged.
- **On failure:** `MODEL_ACCESS` in phase `first_turn` naming the reason
  (`errors.md`). The turn ends with that message before its prompt is
  sent. Nothing is cancelled, put to sleep or destroyed: the VM, its
  launch and its reservation are kept. A fault of the node itself is the
  node's own error.

## Lifecycle phases

### 13. sleep and wake

- **Owner:** `phases/sleep.rs`, `phases/wake.rs`.
- **Inputs:** launch id (or, for a legacy row, its machine name).
- **Sleep:** provider hibernate; already hibernated is success.
- **Wake:** provider start, then the `boot` and `node` checks. A node that
  answers health keeps its claim (hibernation keeps memory). A node that
  does not (the VM restarted) is started again and re-claimed with the
  client's token for launch records; legacy rows report
  `NODE_UNREACHABLE` instead, because they are never re-claimed.
- **On failure:** sleep and wake never destroy anything. The VM and its
  reservation are kept and the failure is reported with `next: retry`.
- **As built (B7):** `phases/lifecycle.rs`, served as `POST
  .../{id}/sleep` and `.../wake`. Both act only on the instance the launch
  recorded, found under its name with its generation. A wake answers
  `pending` (phase `wake`) and the client advances it until the node
  answers `/health`, within 3 minutes; a wake that fails or times out
  leaves the launch `sleeping` with the failure attached. A node that does
  not answer is not re-claimed in B7. The client phases are in the launch
  module since follow-up 1, but a re-claim on wake also needs sync again
  and is still a later follow-up. Legacy rows still sleep and wake through
  `/v1/cloud/vms` as today, and so does a launched machine the client did
  not launch in this run of the app; both paths share the reservation.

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
- **On failure:** the launch stays `cleanup_pending`, with `CLEANUP_PENDING`
  naming what remains ("VM `<name>` still exists", "reservation not yet
  released"). It is retried by the next advance or list for that tenant and
  by the client's driver with backoff (30 s, doubling, up to 1 h), and
  never becomes "uncertain". The original failure stays the headline; the
  cleanup state is attached to it.
- **Never:** destroy a legacy row's VM unless the user asked to destroy
  that machine, or destroy a VM without this launch's generation label.
- **The sweeper, as built (B7):** `phases/sweep.rs`. aura-api has no
  background process on its hosting, so the sweep runs at the start of a
  caller's own launch, for that tenant, at most two launches per start and
  within half the start budget. It cleans launches that are `running`,
  `pending` or `cleanup_pending` and idle for 10 minutes, except the
  requesting member's own (the start resumes it) and a wake. It never
  touches a launch that reached `ready_server`, whose client may have
  published the machine, and never a legacy row, which has no launch.
- **A launch whose reservation is gone** (the old path destroyed its
  machine) is closed by the member's next start, recorded `failed` with
  nothing left, so the start makes a new launch instead of resuming a
  machine that no longer exists.

## Request budget, worked through

An `advance` starts phases while under 20 s and stops before any phase
whose worst case would pass 55 s:

| Phase | Worst case |
|-------|-----------:|
| create | 30 s |
| boot (one poll) | 5 s |
| node (health + start) | 23 s |
| plans | 10 s |
| claim | 5 s |
| secure (four calls) | 20 s |

The rule is: start a phase only when the request has used less than 20 s
**and** the time used plus the phase's worst case stays under 55 s. A
request at 19 s still starts `create` (19 + 30 = 49 s); a request at 21 s
starts nothing and returns `pending` with `retry_after: 0`. Vercel's 60 s
limit is never reached. A typical launch takes three to five advances.
