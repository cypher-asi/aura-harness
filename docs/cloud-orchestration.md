# Cloud orchestration plan and execution record

**Release scope.** The harness, API and database changes ship together.
Publishing code, activating a hub and transferring the Git lease are separate
events. Verify the installed process and lease before reporting cloud ownership.

The acceptance test is a disconnected desktop. An authorized cloud hub should
route work to remote members and coordinators, reconnect to the live merge
runner, and recover after interrupted requests. Only the API provisions
managed machines. Git remains the authority for the single queue writer.
Selecting Cloud delegates the required hub permissions from the signed-in device.
Only the controller can initiate an explicit queue transfer.

## Findings at the start and implementation order

1. **Make launch identity and state transitions authoritative.** A lookup by
   member or idempotency key can return a different attempt. The phase driver,
   sweeper and lifecycle handlers also act on state read before leasing.
   Validate the returned record on both lookup and reservation races. Use a
   common leased execution path, recheck eligibility under the lease, release
   on errors, and read back lost writes. Exercise conflicts, stale observations,
   and interrupted requests against the real router and fake provider.
2. **Use one client driver.** Start, resume, wake and cancellation currently
   disagree on retries and completion. Bound polling and ambiguous replies,
   pin the launch identity and keep cancellation on DELETE. A stale cleanup
   must leave any successor intact. Preserve one-shot identity changes.
3. **Route coordinator work through the member pipeline.** Remove the extra
   launch in inbox handling. Honor restoration, busy and withdrawal checks,
   preserve owed mail and defer cloud hub sleep until recall succeeds and no
   other coordinator needs it. Never execute tools on the hub.
4. **Make the runner monitor reconcile the existing owner.** Replace the
   inactive replacement ladder with explicit observation, fenced reconnect
   and waiting. Check deadlines even on empty queues. Preserve verified
   process, repository, epoch and Git ownership checks. Never prepare,
   replace, transfer or admit a local writer during unattended recovery.
5. **Connect the roles.** Audit the actual cloud hub authentication and
   transport to the runner. Give a live, explicitly authorized hub only the
   operations necessary for following an existing owner. Reuse live-grant,
   private-machine and tenant checks. Preserve device behavior, revocation,
   existing grants and the production handoff hold.
6. **Verify and document.** Run focused fault, restart, isolation and
   cross-role tests, project format, size and lint checks. Record results,
   deployment order, prerequisites and remaining live checks. Use local
   fixtures and disposable Git remotes. No production transfer, provisioning
   or credential changes are part of this repository change.

## What changed

| Role | Authority | Recovery when the desktop is away |
|---|---|---|
| Cloud hub | One active, private hub and its signed grant | Detaches closing clients, restores placements and runs the inbox. An explicit power action still stops the service. |
| Coordinator | The member placement and turn pipeline | Waits through reconnects, retains blocked work and keeps planning remote. A failed recall or another remote coordinator keeps the hub awake. |
| Agent | The API launch record and a generation-bound machine receipt | Reuses the launch key on an unanswered request, proves token possession and checks readiness before publishing. |
| Merge runner | Enrolled process and live Git lease at a specific epoch | The hub follows the owner, submits pushed heads, mirrors holds and results, and retries even when its own journal is empty. The runner checks and lands. |

The controller and cloud follower share queue synchronization. Only the
controller can initiate an explicit transfer or change a pause. The monitor
no longer upgrades, drains, recycles, replaces or rolls back a runner.
A follower opens a journal without starting a local processor, calling the
desktop GitHub CLI or running background Git scans with desktop credentials.

### How failures resolve

- **Lost launch response.** The client retries only operations that can be
  replayed on the same attempt. Polling has a ten-minute limit, at most
  240 polls and at most three consecutive unanswered calls. Identity changes
  stay one-shot. An inconclusive capabilities call stops startup. Only a
  confirmed older protocol or missing route selects legacy bootstrap.
  After a lost wake response, the client reads the same launch once. It
  advances only a pending wake and never repeats the power request.
- **Interrupted wake.** A restarted hub that lost the original token can
  recover with the saved generation, a healthy node and a new claim.
  Sleep may supersede a wake. Conflicting one-shot requests return a
  retryable error until the other lease is released.
- **Changed identity.** The API checks isolation and the provider instance
  against the reservation, including its ten fixed labels. A worker resuming
  after boot verifies the live VM again before sending plans or a token.
  All three stores reject attempts to overwrite a recorded instance ID.
  The client checks a renewed node against the original release and build.
- **Contested updates.** A 60-second lease covers a 55-second phase budget.
  Errors release the lease when possible. Expiry permits recovery after a
  crash. Lost writes are read back or reported as unconfirmed. Sleep and
  wake check the actual machine state before repeating provider effects.
- **Abandoned startup.** The database checks inactivity in the same write
  that takes the lease. A fresh key and lost token can recover a single
  member after ten minutes of inactivity past lease expiry. Cleanup is
  restricted to unpublished attempts and excludes wake operations. A stale
  receipt cannot rotate a replacement node's token or destroy its VM.
- **Permission changes.** A single authorization check covers delegated
  agent, coordinator and runner routes. The API rechecks the live grant,
  machine and tenant per operation. A locked read guards grant changes
  against a concurrent revocation. A missing permission is rechecked after
  a 15-second token exchange cooldown. A failed grant never selects
  desktop credentials. The API rechecks VM spending permission before
  creation and wake. Losing that permission still allows an authenticated
  owner to poll an allocated VM, put it to sleep or clean it up.
- **Deferred assignments.** Coordinator mail queued during placement loss
  keeps its order. A late result for another task cannot discard an owed
  assignment. When a refusal needs manual retry, the inbox snapshot saves
  that hold across restarts without writing provider errors or credentials.
- **Branch publication.** The hub verifies the placement, repository and
  branch before using a scoped GitHub member credential for the relay.
  An unpublished branch stays with its agent and generates a notice.
  A pushed head awaiting runner submission stays in the journal.
  A stale page or duplicate head cannot overwrite its newer successor,
  even when both share a queue ID. A refused submission leaves independent
  branches eligible for retry. Unknown ownership keeps local landing closed.
- **First page after transfer.** The desktop can publish a lease on Git
  before a standby has observed its new epoch. For a pinned page with zero
  finished entries, the API waits up to 28 seconds on the exact refusal
  that the runner has yet to confirm its lease. The desktop retains the
  staged client in memory and checks the same owner and epoch before
  attaching. The queue stays closed locally until verification succeeds.
  On restart, a fresh Git read takes priority over a stale Local choice.
  The desktop reconnects to the running owner and saves Cloud only after
  verification. A renewal can advance the expiration between the Git read
  and the probe without changing the owner or epoch. An earlier expiration,
  a different owner or epoch, or an expired record fails verification.

## Rollout and acceptance

1. Ship the database library with the API first. No schema migration is
   required. An older API cannot enforce the new generation check during
   reclaim. Confirm the published release, active private hub, VM spend
   authority, model access and linked GitHub account.
2. Activate Cloud in the updated app or use `aura cloud activate`. Selecting
   the cloud runner with an active hub also upgrades its live grant. Both
   paths use the signed-in device and verify the current key before requesting
   `hub:agent-launch` and `hub:runner-follow`. Neither requires a local Boxd
   key or separate grant command. Existing `hub:coordinator` reservations
   survive. A missing, expired or revoked identity still needs authentication.
3. For the queue, use an existing enrolled runner, live Git lease and
   matching checkout with a clean GitHub HTTPS origin. Older placements
   missing the recorded repository cannot relay branches. Preserve their
   work before any authorized re-placement. The 20-minute guest renewal
   rotates GitHub access. It does not extend the seven-day installation
   receipt. Expired or mismatched evidence stops the link. A fresh device
   preparing an existing, verified idle candidate refreshes its GitHub access.

   The node recognizes the published image alias from `/workspace` to
   `/var/lib/aura-workspaces/current`. On an older installed node, only the
   exact pre-write layout refusal allows the API to repair an unused image.
   It verifies the origin, target, branch, checkout and absence of a journal,
   exchanges the two paths atomically, and retries once on the same pinned
   process. The node still verifies the repository ID and live lease. An
   ambiguous response never triggers an automatic retry.
4. On disposable infrastructure, disconnect the desktop during an assignment,
   restart the hub after a lost launch response, and verify one machine and
   one delivered task. Ship a branch from the managed agent and verify its
   exact commit enters the queue once and lands after checks. Test a manual
   pause and an interrupted submission. Confirm the current Git owner and
   epoch remain unchanged. Revoke access and verify the next operation is
   refused. Exercise failed recall followed by successful last-coordinator
   recall. These live checks remain outstanding.
5. For rollback, remove delegated access through the device grant controls.
   Preserve the remote journal, branches and existing owner. Check the live
   lease and process before any operator action. Keep the
   [runner handoff hold](../repos/aura-harness/docs/runner-handoff-hold.md)
   in force. A release rollback must not start an older automatic supervisor.

## Local verification

Run [check-cloud-orchestration.sh](../scripts/check-cloud-orchestration.sh)
from the monorepo root. It uses local providers, signed requests and
disposable Git remotes. The default includes loopback tests. With
`AURA_DB_TEST_URL` pointing at a disposable PostgreSQL database, use
`--postgres` to add the pooled store contract and lease races.

```sh
bash scripts/check-cloud-orchestration.sh --sandbox
```

The restricted suite passed 1,989 tests. Counts exclude repeated runs,
test subprocesses and ignored cases.

| Area | Passed | Coverage |
|---|---:|---|
| Launch service and hub client | 146 | 121 launch units, 12 wire and route tests, 13 client tests |
| API | 230 | 220 units, nine signed hub tests and the memory store contract |
| Database | 26 | Query checks, row types and store behavior |
| App, CLI, core auth, cloud engine and Git relay | 832 | 763 app units, one headless integration, 60 engine, six relay, one CLI and one core auth test |
| Managed node | 10 | Published and legacy paths, repository and target checks, authenticated staging and ownership |
| Merge queue | 745 | 529 units and 216 local Git integration tests |

The signed recovery test seeds a reservation using a fixture release. It
loses the reply, retries through the API, reaches readiness, renews the hub
token and claim, and checks one VM allocation, one coordinator reservation
and the same runner lease. The engine separately tests provisioning and
restart with a grant and an empty device vault. The Linux process-group
fixture also passed 100 consecutive runs after waiting for the child process
to finish starting.

Standalone PostgreSQL 18 executed the lease, swap and grant lock queries
against disposable tables. The pooled two-connection test compiled. The
sandbox blocks socket binding, so loopback HTTP, Git credential exchange
and pooled PostgreSQL still need a network-enabled test host. Four
workspace and history tests also need a clean temporary directory outside
a checkout. Here the sandbox provides a `/tmp/.git` directory. Six other
tests carry their existing ignore annotations.

Formatting, strict Clippy, repository invariants, file-size and whitespace
checks passed. See [launch testing](../repos/aura-harness/docs/cloud-boot/testing.md)
and [queue verification](../repos/aura-harness/docs/runner-handoff-hold.md)
for follow-up checks, including the separate live rollout criteria.

## Design basis

- [Kubernetes controllers](https://kubernetes.io/docs/concepts/architecture/controller/)
  describe how a controller reconciles observed and intended state. A wake or
  reconnect reads current ownership each time.
- [AWS on idempotent APIs](https://aws.amazon.com/builders-library/making-retries-safe-with-idempotent-APIs/)
  informs how the server separates a duplicate request from conflicting intent.
- [AWS on timeouts and retries](https://aws.amazon.com/builders-library/timeouts-retries-and-backoff-with-jitter/)
  informs the single budget around retryable calls.
- [AWS on leader election](https://aws.amazon.com/builders-library/leader-election-in-distributed-systems/)
  informs the lease checks at the point of action.

Use the existing launch record, hub event loop and queue lease. Adding a
second scheduler or a second source of ownership would create another
recovery problem. Share the mechanisms and keep each role's authority explicit.
