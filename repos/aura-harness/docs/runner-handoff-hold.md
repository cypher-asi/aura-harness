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
observations are not attestation from a running candidate. No live transfer
entry point was added. A managed agent claim cannot authorize queue writes.

Recheck `failed_replacement_preserves_the_original_runner_without_provider_calls`
in `aura-engine-cloud`, `recovery_is_held_without_consuming_a_retry` in
`aura-app`, and `cloud_hub::fleet` in the API integration suite. None identifies
the production supervisor. Keep the hold until the evidence above is available.
