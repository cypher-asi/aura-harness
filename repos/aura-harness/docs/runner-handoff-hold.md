# Managed runner rollout hold

**Hold controller upgrades, restarts, slot enrollment and runner replacement.**
The production Aura API is the only allowed Boxd launch authority, before or
after hub activation. Never use a local key, a local build, or shared VMs to
work around the hold. A successful Vercel deployment does not identify the
running desktop, hub process or queue runner. Matching node and hub build
hashes establish agreement, not the source revision. Verify each separately
against trusted release provenance before lifting the hold.

## Exposure

The supervisor predates the managed client. In `factory/runner/supervisor.rs`
a stalled queue can trigger two recycles and then replacement after lease
expiry or absence. A build mismatch can trigger drain and automatic upgrade
between jobs. Previously `hub/queue_runner/replace.rs` destroyed the old VM
before creating the next under the same name. The name is also the lease
identity. A failed start could therefore lose both the runner and its cache.
Revision `6e9103b6` removed local launch authority but did not remove the
old supervisor. An older process does not acquire guards just because Git
merged them. Existing idle policies, provider-side hibernation, explicit
operator actions, initial connection after restart and external updater
policies remain outside the monitor guard. Do not rely on a manual promise
not to replace as a substitute for checking those policies.

The guarded monitor retains its link and skips automatic drain, rollback,
upgrade, recycle, replacement and unhealthy linked restart. It keeps polling;
a stuck queue may deliberately remain stuck. Legacy same-name replacement
returns an error before any provider call. The managed API independently
rejects queue-slot destroy and hibernate even for a fresh enrolled owner.
There is no client-supplied readiness override. This is containment, not a
successful migration or a live hold on older processes.

## Decision: managed reconnect is not a start

EXP229 found that the old start path requested an unsupported base snapshot
before claim. Managed hubs now branch before that request. A missing pin,
missing or ambiguous incumbent, expired grant, unavailable API, or failed
lease read means wait. Do not claim, wake, resize, bootstrap, retarget,
clone, recycle, replace, restart, change ownership or open the local gate.
A stop or an existing link wins. This neither recovers an absent runner nor
changes an already running controller. Explicit operator actions remain
outside this recovery mechanism.

### Explicit candidate transfer is separate from incumbent recovery

The managed desktop switch has a separate, operator-enrolled path described
in `repos/aura-api/README.md` under “Managed queue candidates”. Only a user
switch can prepare a distinct runner; reconnect and the supervisor never do.
On disposable infrastructure, verify that a stopped, missing or mismatched
candidate leaves the local queue unchanged. Check that manual pause and
waiting heads survive staging and that the candidate cannot take a free or
expired lease. Verify the transferred epoch with Git and a confirmed page,
then one checked landing, renewal with the desktop off and a drained switch
back to local. Use a new slot for another trial. A lost reply is not proof
that the lease did not change; read it back before proceeding.

**Ownership, readiness and restart preference are separate.** Git commits
ownership at the successor epoch. The effective owner can therefore be a
cloud runner even if there is no desktop link. A staged journal, matching
owner name or live Git lease alone does not prove readiness. Before publishing
the link, the desktop needs a non-drained page from the pinned process and
repository at that epoch, then a fresh matching live Git lease. A linked
switch probes again. Verification at switch time is not ongoing health.

- If the transfer reply is lost, only a readback of the same live local
  owner and epoch permits local admission again. Unknown ownership or a
  transferred lease without readiness leaves local admission closed. Do not
  replay the transfer, force local placement or resubmit the journal. Inspect
  Git and reconcile the existing owner; recovery probes that incumbent rather
  than staging a replacement.
- If verification succeeds but saving the restart preference fails, the
  verified link stays active. The warning concerns the next startup, not a
  rollback. Check the saved placement and local marker before any restart;
  do not repeat the transfer to repair a filesystem error.

`cargo test -p aura-exec-merge-queue --test it runner_standby` checks the
Git transition on a disposable origin. It does not prove the deployed node,
provider, publisher or desktop. The production hold above still applies.

### Required server contract for the legacy incumbent

The production relay does **not** implement this contract. A 404 is a
refusal. Do not infer support from a deployment, inventory or agent bootstrap.

1. `POST https://api.aura.ai/v1/cloud/fleet/runner/reconnect` uses the fresh
   zID bearer and `name`, `repository`, `repository_id` and `target`. The
   server must independently verify enrollment, authenticated tenant, exact
   labels, isolation, immutable VM and running process identity, repository
   and target, and the current Git lease against that process. Never issue a
   grant from a name match alone: lease owners are names, not VM IDs.
2. Return HTTP 200 with the `Grant` in `managed/reconnect.rs`: scope
   `queue-incumbent-v1`, `identity_id`, `tenant_user_id`, `instance_id`,
   running `machine` (fleet slot), repository fields and target, `lease`
   (`owner`, positive `epoch`, `expires_at`), grant `expires_at` and a
   scoped opaque `token`. Use UTC timestamps, no caching or redirects.
3. Relay only ordinary queue traffic under `/v1/cloud/fleet/runner/v1/queue/`
   with that token. Revalidate the account, instance, process, repository,
   target, live owner and epoch on **every** call, including writes. Deny
   lifecycle, exec, drain and handoff. Never route to a replacement. The
   client ignores the returned domain and reads `page?finished=0` to verify
   owner, repository ID and non-drained state. Under the link lock it checks
   the exact Git lease again without taking it. A concurrent renewal can
   require a fresh attempt; no expiry grace is accepted.

The disposable tests model the grant and relay, not real server enforcement.
There is no automatic grant renewal or live stream on this link. When a
session expires, server refusal leaves turnover held; prove revocation and
safe session renewal separately before relying on sustained operation.

### Bootstrap while the queue cannot land its own repair

- Prefer waiting for the verified incumbent to resume ordinary processing.
  Preserve the journal and reconcile pending entries by branch and SHA. The
  pending work reported as q1666 (`4808324ab`, agent bootstrap and handoff
  tests) is separate; do not duplicate or resubmit it. Historical Git also
  uses q1666 for a different change, so the number alone is insufficient.
- If waiting is impossible, request separate release-owner approval for an
  independent protected CI build and signed release of the reviewed API and
  controller revisions. First prove the relay and fencing on disposable
  infrastructure, including expiry, stop races and unchanged pending work.
  Require explicit authorization for any hold exception, a single controller
  and a rollback that retains the same incumbent. Without those guarantees,
  stay held. A queued PR is not a deployment. Never bypass branch protection,
  edit a live lease, run a local Boxd workaround or install a developer build.

### Independent release gates when the queue is unavailable

This is a release decision, not permission to deploy. Stop at the first
missing item. A client-only build cannot restore a missing server contract.

1. Record the release owner's approval, reviewed controller and API commit
   SHAs, locked dependencies, protected CI run IDs, artifact digests and
   signatures. The independent builder must not need the stalled queue or
   write to its journal. Reject moving branch tips and unverified artifacts.
2. Checkpoint the journal read-only. Match entries in order by repository,
   target, branch, head SHA and state against the authoritative history.
   Preserve in-flight work, holds and pending q1666 exactly once. Stop on
   missing, duplicate or unexplained entries; do not replay the journal.
3. In isolation, show that the same instance and process remain authoritative,
   that only one controller can write, and that stale grants cannot read or
   write after account, instance, lease or process changes. Verify a missing
   pin sends no request and a renewed expiry requires fresh evidence. Compare
   the journal before and after refusal. Record the results without tokens.
4. Require a separate rollout decision for those exact artifacts. If identity,
   lease, relay enforcement or journal continuity cannot be proven, the
   rollback state is **no controller link**: invalidate the scoped session,
   keep the takeover gate closed, and leave the runner, lease and journal
   untouched. Never switch back to a controller that can start a machine.

## Required evidence before releasing

1. Verify the actual controller, runner and active API revisions, update
   settings, idle policy and current lease using authorized read-only state.
   Keep the incumbent reachable; do not test rollback on the live runner.
2. Approve an immutable, verified build in the existing production account.
   Bind its release and distinct candidate slots to the authenticated tenant
   using the server-only enrollment described in the Aura API README.
   Never reassign a slot, publish private manifests or copy the key.
3. On disposable infrastructure, prove scoped, revocable grants, role-bound
   node installation, authenticated claims and a first successful agent task.
   Verify the candidate build, repository, target and health without granting
   a second writer. A VM allocation or successful HTTP response is insufficient.
4. Checkpoint and reconcile pending work. Demonstrate a serialized lease
   transfer to the distinct candidate, rejection of stale writes, and exactly
   one landing. Failure before handoff must leave the incumbent and its link
   intact. Failure after transfer must support a fenced rollback. Only retire
   the old VM once the successor is proven ready and authoritative.
5. Require explicit rollout approval after those tests. Do not remove the
   guard merely because the deployment or unit tests passed.

## Disposable evidence, not a rollout switch

`cargo test -p aura-exec-merge-queue --test it lease::` uses a temporary bare
Git origin. The staged successor test injects readiness observations, rejects
wrong identity, build, origin, target and health, then exercises actual lease
release, takeover, rejected writes, rollback and a single landing. The
observations are not attestation from a running candidate. Exercise the
explicit switch separately on a disposable enrolled slot. A managed agent
claim cannot authorize queue writes.

Recheck `failed_replacement_preserves_the_original_runner_without_provider_calls`
in `aura-engine-cloud`, `recovery_is_held_without_consuming_a_retry` in
`aura-app`, and `cloud_hub::fleet` in the API integration suite. None identifies
the production supervisor. Keep the hold until the evidence above is available.
