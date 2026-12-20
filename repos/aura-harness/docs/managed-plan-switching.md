# Switching inference on a managed member

A machine reservation belongs to the authenticated tenant, member and installation for its allocation generation. Inference selection never changes those fields, the workspace, the node bearer or the recovery proof. Moving or replacing a member is not a plan change. Use the existing move safeguards and recovery controls independently.

## Deployment

Deploy the API and compatible node CLI and claim listener before enabling the updated hub. Existing sleeping members must keep their allocation, working tree and claim. Check that the installed CLI and running listener support `node claim --stdin --model-only`, including after wake. Use an approved in-place node upgrade for older builds, not a fresh placement. A new image alone does not update existing guests. If no compatible update is available, leave the member in place and use the authenticated file recovery path. Do not copy credentials into the guest. No database migration is needed.

Before enabling the switch, canary on an isolated disposable allocation. Verify Boxd supports expected-spec updates to labels and private secret attachments without reboot, provides new placeholders to subsequent Exec calls, and withdraws detached credentials from egress. Confirm a plan change, a Gateway turn, a denied change, and a delayed request against the previous revision. Check the same instance ID, allocation generation and workspace contents throughout. An already issued Gateway JWT remains subject to its normal expiry (up to 15 minutes); the updated node refuses turns for earlier revisions. This is not a global JWT revocation mechanism.

## Failure and retry

An absent model revision means zero. `select` sends the expected revision and either a grant from the signed-in owner's plan vault or explicit null for Gateway. The API checks the reservation and spend permission, then stages an inert new secret, conditionally changes the attachment, withdraws the previous secret and confirms the resolver update before activating plan access. A refusal or uncertain response stops dispatch. Neither party should retry a paid turn automatically. Refresh inventory, verify the allocation, resolve any missing plan or node support and explicitly submit again. A failed operation may have advanced the revision; do not restore old labels, claim credentials or placeholders. For interrupted provider operations reconcile any orphaned private variables against the current verified attachment before deleting them.
