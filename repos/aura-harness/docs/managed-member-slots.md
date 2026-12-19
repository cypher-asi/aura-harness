# Managed member placement

A sleeping VM still occupies its slot. The original account name is ordinal zero. Additional names append a canonical decimal ordinal (`-1` through `-63`). The range bounds the protocol, **not** the account entitlement. The database grants no extras by default. Any slot grant, or project write access, permits launch; only grants raise capacity. No environment setting authorizes an account, and a signed-in account alone does not: slot zero needs no grant. Provider quotas still apply.

## Rollout and authorization

Apply aura-db migration 0011 before deploying the API. Update every API replica before using the new client or enabling grants: older APIs assume a single reservation per user. Legacy clients select only the primary. Confirm provider quota and billing authorization separately before a privileged operator grants an additional ordinal in `vm_slot_grants` for the exact `(org_id, user_id)`. Application access to grants must be read-only under tenant RLS. Never recycle an occupied grant for a different tenant. Revocation prevents future reservations; it does not cancel a committed reservation or release a machine. To stop growth, revoke unused grants, not assignments. Do not roll back the schema with multiple reservations present.

## Safety contract

Selection takes a member ID, not an entitlement or a provider name. It proposes the lowest available authorized ordinal. Bootstrap verifies the pin and authorization, checks the proposed name, and atomically reserves before creating. The grant is checked again in the insert. Global user/ordinal and user/member uniqueness prevent double allocation even across tenant contexts. Selection is not a lease: a concurrent loser stops rather than looping or silently changing a signed plan. Unknown outcomes stay reserved.

Old rows remain in the primary slot with no invented member identity. A retained recovery record matching the original instance, private labels and generation is required to disambiguate them before offering another slot. If that proof is missing, placement stops for reconciliation even with a grant. Never backfill from names. An exact existing member uses the separate verified recovery path, not a new allocation. Ordinary placement cannot restore an unverified member. The client checks the selected owner namespace, then the exact bootstrap receipt before publishing. Local roster absence is not permission to sweep managed machines.

`VM_CAPACITY_EXHAUSTED` means no authorized free slot. `VM_SLOT_OCCUPIED` can also indicate contention or uncertain identity. Both require manual action. Review the account policy and existing recovery evidence; do not retry automatically, reassign, delete, or wake an incumbent to make room.
