# Testing launch, phase by phase

Part of the [cloud VM launch rebuild](README.md). Every phase in
[`phases.md`](phases.md) has its own tests against fakes, one test drives a
whole launch end to end against fakes, and one short live check runs by
hand on the operator's own signed-in account, touching only the machine it
launches. No test in CI touches boxd, a real VM or a real account.

## 1. The fakes

Both live in `aura-launch::fake`, compiled in and `#[doc(hidden)]` (no
test-only cargo feature, per `.cursor/rules.md` 1.6).

**`FakeProvider`** implements `Provider` over an in-memory set of VMs
(name, instance id, labels, status, domain, exec handlers). Each call can be
scripted to fail, once or always:

| Fault | Meaning |
|-------|---------|
| `Error(kind)` | The call fails and changed nothing (`PermissionDenied`, `ResourceExhausted`, `InvalidArgument`, `Unavailable`). |
| `Timeout` | The call takes longer than its timeout and changed nothing. |
| `LostReply` | The call **took effect** and then failed, as a lost reply does. The one that finds idempotency bugs. |
| `Slow(n)` | The call succeeds after `n` polls (boot, node health). |
| `Foreign` | A VM of the same name with other labels appears (a namesake). |

It records every mutating call, so a test can assert "exactly one create",
"destroy named instance X", "nothing touched VM Y".

Exec is answered by pluggable handlers standing in for the node: health,
start script, `aura node claim --stdin` and recovery provision. The
default claim handler answers like aura-node's `CloudNode::apply_claim`; aura-launch
does not depend on aura-node (that would tie the two workspaces together,
and aura-node already depends on aura-engine-cloud). The end-to-end test in
aura-app, which depends on both, plugs in the in-process node from
`crates/surface/aura-app/src/cloud/test_node.rs`, so the real claim code
runs there.

**`MemoryStore`** implements `LaunchStore` with the same compare-and-swap
and uniqueness rules as Postgres (one open launch per member, idempotency
key per user, ordinal and member uniqueness). A shared contract test runs
against both it and Postgres so they cannot drift. It lives in aura-api
(B5), whose `LaunchStore` over aura-db is the Postgres side: aura-db cannot
depend on the trait without tying the client's build to sqlx.

**Clock.** Leases, the boot deadline, `retry_after` and the sweeper read an
injected clock (as `cloud_hubs::Clock` already is). Tests advance it; no
test sleeps.

## 2. Unit tests per phase

In `repos/aura-api/crates/aura-launch/src/phases/<phase>/tests.rs`. Each is a
table: input state plus fault in, record state plus `LaunchFailure` out.
Every failing row asserts `phase`, `code`, `next` and `cleanup`, and that
the message contains the identifying values and no provider text.

| Phase | Cases that must be covered |
|-------|----------------------------|
| authorize | stale sign-in; allowlisted; writer; not writer; no GitHub link; GitHub unreachable. |
| preflight | each prerequisite missing alone (schema 12, no release, snapshot building, GetVm denied); all present. |
| reserve | first launch takes ordinal 0; a matching retry returns the same launch, including a racing reservation. Reject a different token, member, install or plan before returning an incumbent. Cover an already placed member, a provider-only VM on ordinal 0 makes the launch take 1, with no grant (RUS1001's cases, ported); a second member of the same user gets a new machine; ordinals continue past 63; a freed name is taken first; a legacy machine whose member cannot be read gives `CAPACITY_EXHAUSTED`; concurrent reserves of one ordinal: one wins, one gets `SLOT_CONTENDED`. |
| create | no VM: one create; our generation present: adopt, no create; `Foreign`: `SLOT_CONFLICT`, nothing destroyed; `LostReply` then advance: adopts, still one VM; quota error. |
| boot | running at once; `Slow(3)`: three `pending` with `retry_after`, then done; deadline passes: `BOOT_TIMEOUT`; instance replaced under the name: `SLOT_CONFLICT`. |
| node | health answers: start skipped; start succeeds; start exits 1: message carries exit code and masked log tail; digest mismatch. |
| plans | no plan: skipped; attach; already attached; secret setup refused. |
| claim | valid; token hash mismatch; wrong build, protocol, port, sealed; claim run twice: same result; node unreachable. |
| secure | each sub-step failing alone; enrollment configured and not; enrollment re-run after a lost reply attaches once. |
| sleep, wake | already asleep or awake; wake with node alive keeps claim; wake with node down on a launch record re-claims; same on a legacy row: `NODE_UNREACHABLE`, no claim; failures never destroy. |
| cleanup | each step failing alone leaves `CLEANUP_PENDING` with the right remainder, and the next run finishes it; destroy of an absent instance succeeds; a VM without this generation is never destroyed; the original failure stays the headline. |

## 3. Cross-phase properties

In `aura-launch/src/phases/tests/`:

- **Interrupt anywhere.** For every provider call a full launch makes, run
  the launch, inject `LostReply` or drop the future at that call (a killed
  function), expire the lease, and advance again. Assert: it ends `ready`
  with exactly one VM and one reservation, or `failed` with none. This
  single loop covers the past "unknown outcome" and orphan-VM failures.
- **Concurrent advances.** Two advances on one launch at once: exactly one
  runs each phase; the other returns the current state.
- **Every failure is cleaned.** For every phase and every fault, the run
  ends either `ready`, `refused` with nothing made, or `failed` with the
  provider and store empty, after at most N sweeper runs.
- **Errors are well formed.** Every `LaunchFailure` the above produce has a
  non-empty message, a `next`, and no string from a provider reply.

## 4. Integration and end to end

| Layer | Where | What |
|-------|-------|------|
| Store | `repos/aura-db/crates/aura-db/tests/it/launches.rs` | Migration 0012 applies on top of 0011 with existing rows, which stay legacy rows; RLS hides other tenants; idempotency key and one-open-launch constraints; the reservation written with the launch; concurrent reserves of one slot; lease compare-and-swap, immutable instance IDs and a two-connection race between a sweeper and resumed work. |
| Store contract | `repos/aura-api/crates/aura-api/tests/it/launch_store.rs` | The same contract cases against `MemoryStore` and against aura-api's Postgres store. |
| Router | `repos/aura-api/crates/aura-launch/tests/it/routes.rs` (B5a) | Start, advance, ready, enroll, get, delete and capabilities over HTTP with the fakes: status per `next`, body shape, request id, `Retry-After`. |
| API routes | `repos/aura-api/crates/aura-api/tests/it/github/managed_runner/agents/launches.rs` (B5b) | The same router served by aura-api over its fake boxd, GitHub and Blob: a launch runs to `ready_server` with the client's node token in the claim; old `/vms` and new routes see each other's `account_vms` rows. It sits beside the old path's tests to share their fixtures. |
| Legacy rows | same file | A sleeping VM with an `account_vms` row and no launch record (EXP294's case): a launch for another member (placed beside it on the next name, with no grant), its own member's start, a list and the new machine's cleanup leave its row and VM unchanged, and nothing but reads touch it. Ten sweeper runs beside an abandoned launch leave it as it was too (`aura-launch/src/phases/sweep/tests.rs`, B7). |
| Wire | `aura-launch/tests/it/wire.rs` and `aura-engine-cloud` | Golden JSON fixtures for every request, response and every `Code`, read by both server and client tests, so either side changing the wire fails the other's tests. Includes a response with an unknown code and extra fields: the client shows `message`. |
| Skew | `aura-engine-cloud/src/managed/launch/tests.rs` (B6) | An API without `/v1/cloud/launches`: the client keeps the old path. A code, next action and cleanup state from a newer server (the shared `unknown_code_extra_fields.json` fixture): the server's message is shown, not a generic denial. |
| Client flow | `aura-engine-cloud/src/managed/launch/tests.rs` and `managed/provision_tests/launch.rs` | The real request builders and response decoders exercise the Axum router over `FakeProvider` and `MemoryStore` without binding a TCP port. Cases cover stale generations, mismatched IDs, lost acknowledgements, capability outages, cancellation during readiness, failed probes, restart and claim renewal. |
| End to end with a real node | `repos/aura-harness/crates/surface/aura-app/src/cloud/hub_e2e_tests/launch.rs` (B8) | The client's launch driver against aura-launch's router over its fake provider, with the in-process aura-node from `cloud/test_node.rs` answering health and claim: aura-node's real claim code takes the client's own token, the build the release pins is the one it reports, and its API takes that token and refuses an earlier one. Sync and the probe run in the managed placement's own tests until B9. |

The signed hub tests in `aura-api/tests/it/hub_tokens/orchestration/`
seed a reservation with a fixture image. The signed API calls then resume
it, reach readiness, renew the claim and verify the same coordinator
reservation and runner lease. Other tests revoke spending permission or
isolation between operations. The engine exercises launch, restart and
renewal with a fixture grant and an empty device vault.

Run the [orchestration checks](../../../../scripts/check-cloud-orchestration.sh)
from the monorepo root. The default uses local listeners and disposable
Git repositories. Set `AURA_DB_TEST_URL` to a disposable database before
using `--postgres` to include the pooled store contract and race tests.
The restricted `--sandbox` mode omits listeners and cases that need a
temporary root outside a checkout.

```sh
bash scripts/check-cloud-orchestration.sh
bash scripts/check-cloud-orchestration.sh --postgres
bash scripts/check-cloud-orchestration.sh --sandbox
```

## 5. Live smoke check, on your own account

`repos/aura-harness/scripts/cloud-boot-smoke.sh` (B8) runs
`cargo run -p aura-engine-cloud --example cloud_boot_smoke`, so the real
client driver talks to the deployed API. It is never run in CI. The steps
live in `aura_engine_cloud::smoke`.

It runs on the signed-in user's account and leaves existing machines alone.
It lists those machines, checks capabilities and launches a new VM for a
throwaway member. At `ready_server`, it waits for the public `/health`
handler, reads the member's record head with the launch token and confirms
`ready`. It then hibernates and wakes the VM, waits for health again,
reclaims the same allocation and reads the record head with the new token.
The check destroys its VM and verifies that it disappeared from inventory.

The authenticated reads exercise `GET /agents/{id}/head`. The public
`/health` response alone cannot verify a claim. This check uses a single
client process and no model. A passing result leaves restart recovery,
model authorization and inference unverified. To check those paths, also
verify that the first selected-model turn completes on the saved VM after
an idle wake and after restarting the desktop.

The check prints the account and each step's duration. Exit 0 means all
steps passed, 1 identifies a failed step and 2 indicates a guard refusal.

### Running it

1. Sign in to the Aura desktop app (or `aura login`) on this computer.
   Launches need a ZID sign-in under 10 minutes old, so sign in again
   shortly before running it.
2. From `repos/aura-harness`:

   ```
   scripts/cloud-boot-smoke.sh
   ```

It reads the app's own sign-in from `~/.aura` (the keyring first), as the
`aura` CLI does, so no password, token or account id is typed, passed or
printed. The app can stay open: both share the session through the vault's
cross-process refresh lock.

What the account needs: a release CI has published, and either a cloud
VM grant (any `vm_slot_grants` row) or write access to the linked GitHub
project. Its other machines don't matter: a user has no fixed number of
slots, so the throwaway member gets the next free name. No
server environment setting is involved.

| It answers | Do |
|------------|----|
| `SIGN_IN_REQUIRED` | Sign out and in again in the app, then rerun within 10 minutes. |
| `ACCESS_DENIED` | The account has no slot grant and no project write access; an operator adds a `vm_slot_grants` row. |
| `CAPACITY_EXHAUSTED` | A machine whose member cannot be read blocks placement; destroy it if you don't need it. |
| `SERVICE_NOT_READY` | The message names the missing prerequisite (schema, published release, snapshot). |

Options: `AURA_SMOKE_ACCOUNT=<ZID identity>` refuses to run as anyone
else; `AURA_SMOKE_INSTALL` sets the machine's `aura.install` label
(default `cloud-boot-smoke`); `AURA_SMOKE_HOME=<folder>` signs in from a
dedicated folder with a file-only vault instead (sign it in first with
`scripts/cloud-boot-smoke.sh --sign-in`; a folder inside, containing or
equal to `~/.aura` is refused).

### What it touches

- Only the machine it launches. It is for a throwaway member id, new each
  run, so it never meets a real member's machine, and it must not be one
  the account listed before the launch, or the check stops and leaves it.
- After a step past the launch fails, it destroys that machine once and
  says whether it went; it never retries, and never destroys anything
  else. A failed destroy, or a launch that failed mid-way, is left to
  the API's sweeper, and the failure names the machine to destroy from
  the app if it is still there.
- The guards are unit-tested offline (`aura-engine-cloud/src/smoke/guard/tests.rs`).
