# Testing launch, phase by phase

Part of the [cloud VM launch rebuild](README.md). Every phase in
[`phases.md`](phases.md) has its own tests against fakes, one test drives a
whole launch end to end against fakes, and one short live check runs only
on a disposable fixture account. No test in CI touches boxd, a real VM or a
real account.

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
| preflight | each prerequisite missing alone (schema 11, no release, snapshot building, GetVm denied); all present. |
| reserve | first launch takes ordinal 0; idempotency key returns the same launch; second open launch for the member returns it; member already placed; a provider-only VM on ordinal 0 with a grant on 1 takes 1 (RUS1001's cases, ported); no grants and ordinal 0 occupied gives `CAPACITY_EXHAUSTED` listing it; concurrent reserves of one ordinal: one wins, one gets `SLOT_CONTENDED`. |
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
| Store | `repos/aura-db/crates/aura-db/tests/it/launches.rs` | Migration 0012 applies on top of 0011 with existing rows, which stay legacy rows; RLS hides other tenants; idempotency key and one-open-launch constraints; the reservation written with the launch; concurrent reserves of one slot; lease compare-and-swap; stale launches. |
| Store contract | `repos/aura-api/crates/aura-api/tests/it/launch.rs` (B5) | The same contract cases against `MemoryStore` and against aura-api's Postgres store. |
| Router | `repos/aura-api/crates/aura-launch/tests/it/routes.rs` (B5a) | Start, advance, ready, enroll, get, delete and capabilities over HTTP with the fakes: status per `next`, body shape, request id, `Retry-After`. |
| API routes | `repos/aura-api/crates/aura-api/tests/it/github/managed_runner/agents/launches.rs` (B5b) | The same router served by aura-api over its fake boxd, GitHub and Blob: a launch runs to `ready_server` with the client's node token in the claim; old `/vms` and new routes see each other's `account_vms` rows. It sits beside the old path's tests to share their fixtures. |
| Legacy rows | same file | A sleeping VM with an `account_vms` row and no launch record (EXP294's case): a launch for another member (refused, then beside it on a granted slot), its own member's start, a list and the new machine's cleanup leave its row and VM unchanged, and nothing but reads touch it. Ten sweeper runs beside an abandoned launch leave it as it was too (`aura-launch/src/phases/sweep/tests.rs`, B7). |
| Wire | `aura-launch/tests/it/wire.rs` and `aura-engine-cloud` | Golden JSON fixtures for every request, response and every `Code`, read by both server and client tests, so either side changing the wire fails the other's tests. Includes a response with an unknown code and extra fields: the client shows `message`. |
| Skew | `aura-engine-cloud/src/managed/launch/tests.rs` (B6, B9) | An API without `/v1/cloud/launches`, or at another protocol: since B9 the launch fails with `SERVICE_NOT_READY` (the API must be updated) and no `/v1/cloud/vms` request is made; an unanswered capabilities request is `API_UNREACHABLE`, retried, and asked again. A code, next action and cleanup state from a newer server (the shared `unknown_code_extra_fields.json` fixture): the server's message is shown, not a generic denial. |
| Retired actions | `aura-api/tests/it/github/managed_runner/agents/diagnostics.rs` and `agents.rs` (B9), `src/routes/fleet/vms/tests/retired.rs` | `select`, `diagnose`, `bootstrap` and `cancel` on `/v1/cloud/vms`, and `bootstrap` on `/v1/cloud/fleet`, answer 410 `UPDATE_APP` with the logged request id, whatever an old client sends, and touch no machine, reservation or account; a legacy row is still listed, woken and destroyed (`launches.rs`). |
| Client flow | `aura-engine-cloud/src/managed/launch/tests.rs` and `managed/provision_tests/launch.rs` (B6) | The real client driver against aura-launch's router over `FakeProvider` and `MemoryStore`, served on a local port: a launch to `ready_server` claimed with this client's token, `ready`, cancel to nothing left; a failure shown as written and retried only when clean; a lost advance reply advanced again with one machine made. Through the fleet: a launched machine registered, its launch waiting at `ready_server` (since follow-up 2 with no model turn on its node). Register (`provision_tests/launch.rs`, follow-up 1): the same instance again is that entry untouched, another is `HUB_STATE_CONFLICT` and writes nothing. The client phases (`provision_tests/client.rs`, follow-up 1) on a hub launching through the fake API against a stub node: `SyncFiles`, `ImportRecord`, then `Probe`, and `ready` with the seeded commit only after the probe; a failed probe sends no `ready` and the placement's rollback leaves nothing; a failed upload is `WORKSPACE_SYNC_FAILED` and never probes. The probe alone (`managed/launch/probe/tests.rs`): the member's inspection with the node token passes, and a 409, 403, 404, a recovery reply, an unrelated reply or no answer is `SHELL_PROBE_FAILED` quoting no token or private text. In the crate, not `tests/it`, because they share its private provider fixtures. |
| First turn | `aura-engine-cloud/src/managed/provision_tests/first_turn.rs`, `hub/turn/first_turn/task/tests.rs`, `managed/launch/receipt.rs`, `managed/provision_tests/launch.rs` (follow-up 2) | A launch runs no model turn and shows no readiness stage (`Claim` is skipped: the API claimed the node). On a machine launched in this run, against a stub node's processes API: a passing check shows "Checking model access" and is not run again; a denied model is `MODEL_ACCESS` in phase `first_turn` with next `sign_in`, quoting no token or provider text, its turn's stream ends with the message and no prompt, the VM and launch are kept (no `DELETE`) and the next turn checks again; a Gateway model's own grant goes only on the trigger; a node fault (403) is the node's error. A run past its limit is `MODEL_ACCESS`, timed out. Every terminal code maps to its reason or a fixed node message. The plan label must be exactly the selected plan's. Not covered: `run_turn` itself, whose hook only calls `passes_first_turn`; no hub test serves a launched node's whole turn. |
| End to end with a real node | `repos/aura-harness/crates/surface/aura-app/src/cloud/hub_e2e_tests/launch.rs` (B8) | The client's launch driver against aura-launch's router over its fake provider, with the in-process aura-node from `cloud/test_node.rs` answering health and claim: aura-node's real claim code takes the client's own token, the build the release pins is the one it reports, and its API takes that token and refuses an earlier one. Sync and the probe run against a stub node in the client-flow tests above (follow-up 1), not against the real node here. |

Commands, run from each project's folder:

```sh
cargo test -p aura-launch
cargo test -p aura-db --test it launches::
cargo test -p aura-api --test it launch::
cargo test -p aura-engine-cloud --test it launch_flow::
cargo test -p aura-app --lib cloud::hub_e2e_tests::launch
```

## 5. Live smoke check, on a disposable fixture only

`repos/aura-harness/scripts/cloud-boot-smoke.sh` (B8) runs
`cargo run -p aura-engine-cloud --example cloud_boot_smoke`, so the real
client driver talks to the deployed API. It is never run in CI and never
on a real user's account. The steps live in `aura_engine_cloud::smoke`.

Steps: capabilities; start a launch for a throwaway agent id; advance to
`ready_server` and confirm it `ready`; check the node answers `/health`
with the launch's token (the probe); sleep; wake; probe again; destroy;
check the account lists no machines. It prints each step's duration and
stops at the first failure, printing the `LaunchFailure`. Exit 0 passed,
1 a step failed, 2 a guard refused.

Run it from `repos/aura-harness`, first to sign the dedicated folder in,
then to check:

```
AURA_SMOKE_ACCOUNT=<fixture ZID identity> scripts/cloud-boot-smoke.sh --sign-in
AURA_SMOKE_ACCOUNT=<fixture ZID identity> scripts/cloud-boot-smoke.sh
```

Guards, all checked before the first request:

- `AURA_SMOKE_ACCOUNT` must equal the signed-in ZID identity, read from a
  dedicated folder (`AURA_SMOKE_HOME`, default
  `~/.aura-cloud-boot-smoke`) with a file-only vault; the user's own
  `~/.aura` is never used, and a folder inside it, containing it or equal
  to it is refused. (`aura login` always writes `~/.aura`, so the smoke
  check signs its own folder in with `--sign-in`.)
- The account's machine list must be empty at the start. Anything there
  means this is not the disposable fixture, and the script stops.
- It only ever deletes the launch id it created.
- The guards are unit-tested offline (`aura-engine-cloud/src/smoke/guard.rs`).
- A failure leaves cleanup to the API's sweeper and prints the launch id;
  the script does not retry destructive calls.

The fixture account (its own ZID account and org, one slot, no other
machines) is something only the user can create; see the README,
section 9.
