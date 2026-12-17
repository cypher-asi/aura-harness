### A record for every cloud VM launch

Third step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B3). Nothing uses it yet.

##### Added

- Migration 0012 adds `vm_launches`: one row per cloud VM launch, with tenant row-level security, one launch per idempotency key and one open launch per member. It changes no existing row; a reservation made before it stays a legacy row.
- Store functions to reserve a launch together with its `account_vms` row in one transaction, find it again by key or member, take and give back its phase lease, record a phase only from the phase it ran in while the lease holds, and list stale launches and launch generations.
