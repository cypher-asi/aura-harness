# Managed workspace recovery decision

`cloud_status.reachable` describes node contact, not Git inspection. Use null without evidence. An old node, failed Git operation or missing authorization cannot establish cleanliness. `unsaved.checked` requires a complete inspection; only that and empty lists establish clean. Keep the existing verified-save and explicit loss gates. Never wake for status.

Managed machines use bearer-authenticated `POST /v1/workspace/work` with a member and one operation: inspect, checkpoint (with size limit), or restore. Only the assigned workspace and its trusted repository are eligible. No caller-supplied commands, paths, remotes or credentials, and no provider shell fallback. A missing route means upgrade is required, not permission to discard work.

## Rollout

Deploy the node route and update the hub/app. The node must have an agent claim, an assigned workspace and exactly one hosted member. A current mesh report or successful authenticated inspection establishes contact. Missing or old routes leave inspection unknown; a timeout is not a save receipt. Reconnect if the hub lacks the matching claim. Kept machines without a current managed placement cannot use this path.

Current managed placement seeds a bundle without configuring a trusted origin or Git credentials. **Updating the binaries alone does not enable remote recovery.** Provision the canonical GitHub HTTPS origin matching the Git claim, the current repository credential and access to read and push the member's `refs/aura/wip/` namespace. Keep fetch and push destinations identical and honor the repository lock during refresh. Missing prerequisites return HTTP 412. With no remote tracking refs, even seeded commits can appear unpushed; this conservative result is not permission to discard them.

## Local verification

`cargo test -p aura-node --lib work_recovery` checks claim and workspace admission, independently inspects a disposable bare remote after checkpoint, and restores a separately authored ref into another checkout. `cargo test -p aura-engine-cloud --lib managed_work` exercises the authenticated client against loopback fixtures, including unsupported routes and invalid receipts. These checks do not deploy a node or verify live credentials.
