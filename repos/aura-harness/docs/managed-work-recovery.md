# Managed workspace recovery decision

> **Saves no longer use this path.** No managed machine has the host broker described below, so every checkpoint through it was refused with HTTP 412 ("managed repository recovery access unavailable or unverified"). The hub now reads a managed member's work off its machine and pushes the checkpoint from the user's project (`managed-member-slots.md`, "Checkpoints from a managed machine"). Inspection is unchanged. Restore still asks the node and still needs the broker; without one the hub only reports what the member's checkpoint on `origin` is to the machine. The checkpoint operation of the route stays for a host that has a broker, but the hub does not send it.

`cloud_status.reachable` describes node contact, not Git inspection. Use null without evidence. An old node, failed Git operation or missing authorization cannot establish cleanliness. `unsaved.checked` requires a complete inspection; only that and empty lists establish clean. Keep the existing verified-save and explicit loss gates. Never wake for status.

Managed machines use bearer-authenticated `POST /v1/workspace/work` with a member and one operation: inspect, checkpoint (with size limit), or restore. Only the assigned workspace and its trusted repository are eligible. No caller-supplied commands, paths, remotes or credentials, and no provider shell fallback. A missing route means upgrade is required, not permission to discard work.

## Rollout

Deploy the node route and update the hub/app. The node must have an agent claim, an assigned workspace and exactly one hosted member. A current mesh report or successful authenticated inspection establishes contact. Missing or old routes leave inspection unknown; a timeout is not a save receipt. Reconnect if the hub lacks the matching claim. Kept machines without a current managed placement cannot use this path.

**External prerequisite:** provision a trusted broker on the managed Linux host. This change implements the node client and a disposable test broker, not a production service. Do not put credentials, placeholders, an origin, or a broker address in the bundle. A seeded checkout without remote-tracking branches can conservatively show unpushed commits. Never interpret that as permission to discard them.

## Why a broker

An origin comparison cannot prevent a workspace from changing Git settings during a transfer. Managed recovery uses local plumbing with transport, hooks, fsmonitor and replacement objects disabled. It rejects local filter, diff, include and extension settings. Only Git objects and bounded control frames pass through the node. The broker, not workspace Git, owns network access. Inspection does not contact the broker.

Provide a root-owned `/run/aura/recovery.sock` in a protected directory. The node checks the server's Unix peer UID. Authenticate the node independently on the server and isolate the socket from workspace processes, including Git children. Require an active control-plane assignment binding that peer, machine, tenant and single hosted member to a verified positive repository ID. Node and member strings are assertions to check, never sufficient authority. Resolve the canonical destination from the verified ID and recheck the assignment before publishing. Keep short-lived, one-repository credentials in broker memory only; enforce the exact WIP ref and operation server-side even if the provider cannot scope tokens to refs. Deny expired, ambiguous or changed bindings. Never redirect, retry a write, or fall back to workspace Git. Serialize writers with the repository lock during recovery and do not allow concurrent workspace/config mutations.

## Single-use broker protocol

One Unix stream per operation; the stream is the grant, not a transferable token. Integers are unsigned big-endian. JSON frames start with a 16-bit byte length. A pack is a 64-bit length then a self-contained SHA-1 Git pack (1 byte through 2 GiB including history). Reserve scratch space for staging and unpacking. No commands, URLs, credentials or filesystem paths are accepted. Close on any failure.

1. The node sends `{node, member, operation, target}`. For `checkpoint`, `target` is `{reference, sha}` naming the exact `refs/aura/wip/<member>/<branch>` and local candidate. For `restore`, `target` is null.
2. Within ten seconds return `{scope, repository_id, expires_at, previous}`. `scope` echoes the request, except that restore selects the newest verified member ref by `Aura-Time` and fills in its target (null only after verified absence). `expires_at` is Unix seconds, at most 120 seconds ahead. `previous` is the current remote checkpoint SHA for a save or null for a new ref or restore. All object IDs are 40 hex characters.
3. For a save with a previous tip send its pack first. The node links it as second parent, preserving checkpoint history. For every save the node sends the final 40 ASCII SHA bytes then its pack. Verify objects, trailers, parentage, tree and branch against the authorized candidate; only the history link may change. Enforce repository protection rules and compare-and-swap the exact ref against the granted prior tip or absence. Independently read the ref back. For restore send the selected pack if present, no pack otherwise. Verify the selection before confirming.
4. Return `{verified, published}` with the complete identical lease as `verified` and the confirmed final SHA for save, null for restore. Do not confirm a failed, expired or ambiguous transfer. The node checks exact equality, verifies received packs in disposable bare storage, and applies only the selected SHA after checking the checkout is clean. Cached WIP refs are not inputs. An absent broker, invalid lease or unverifiable receipt returns HTTP 412. A timeout or lost receipt is not proof of a save even if publication occurred.

## Hub restart criteria

Run `cargo test -p aura-node --lib managed_work_survives_hub_replacement` on Unix. Keep the same node listener, hosted member and workspace assignment throughout. Replace the `CloudHub` instance twice, reopening its saved placement each time.

1. After the first replacement, the node must reject the previous bearer with HTTP 401. With the fresh claim, inspection must report the same unpushed commit, tracked edit and untracked file as before. Reachability alone does not count.
2. Before replacing the hub again, match the checkpoint receipt to the exact member and branch ref in the bare repository. Read back the SHA independently and check that its first parent is the unpushed commit.
3. The next hub must refuse to restore over the dirty source. Preserve that checkout and put a clean clone at the assigned path. Require the restored checkpoint SHA to match the receipt, then compare HEAD and file bytes in both checkouts with the original work.

This tests the real HTTP route and Git transfers in one process. A fake fleet supplies the machine and passes fresh claims to the node; a temporary Unix broker uses a private bare repository. This does **not** verify service restart or automatic fleet rediscovery. Live acceptance still requires compatible deployed builds, control-plane confirmation of the same placement and ownership, valid credential issuance, and a trusted host broker with authorized access to the actual repository.

## Local verification

From `repos/aura-harness`, run `cargo test -p aura-node --lib work_recovery`, `cargo test -p aura-engine-cloud --lib managed_work` and `cargo test -p aura-exec-tools --lib checkpoint`. The node fixtures use private temporary sockets and bare repositories. They check a cross-seed round trip, independent restore, repeat saves, misleading remotes, missing or mismatched access, partial snapshots, incorrect packs and dirty checkouts. No production deployment or live credentials are involved.

### Cold API and claim renewal verification (`2be1752125`)

A disposable Linux run passed against PostgreSQL 18.7 with migrations 0001–0010, a private Unix socket and a non-superuser role without `BYPASSRLS`. Four sequential API **test processes** each created a new `PgMakings` pool. They shared no in-memory assignment:

1. `launch` reserved the VM and persisted the receipt. The fixture captured the original and replacement claim inputs generated by the API.
2. One `CloudNode` applied the first claim and hosted the enrolled member. It produced no proof before publication. A real Git history bundle was posted to `/v1/workspace/seed` through the in-process router with the original bearer. A cold API loaded the receipt, checked liveness and accepted the node's `recovery_proof()` bytes through `Allocation::seeded`.
3. After `apply_claim` replaced the token on that same node, another cold API accepted the new proof against the original seed grant. Both returned fingerprints matched their respective tokens and differed. After release and same-name reservation with a different generation, the retained allocation failed liveness, stale attachment returned false, neither generation yielded a receipt and reload failed.
4. A final cold API saw the replacement reservation but could not load an assignment. SQL independently confirmed `recovery_assignment IS NULL`.

**Limits.** The temporary driver passed proof bytes unchanged through `FakeBoxd`, which simulated the retained instance and probe transport. This did not test a deployed HTTP grant, root socket and executable pinning, provider behavior, GitHub mint/publication, concurrent rotation during mint, or database failover. It demonstrated API process replacement, not node restart continuity.

At that revision, run `cargo test -p aura-api --lib recovery` and `cargo test -p aura-node --lib recovery_proof` in their respective workspaces for the separate regression checks. Those checks passed, but do not reproduce the combined experiment: the API unit fixture uses memory and synthetic proofs. The cross-workspace driver was test-only in the disposable archive, not installed on the earlier branch.
