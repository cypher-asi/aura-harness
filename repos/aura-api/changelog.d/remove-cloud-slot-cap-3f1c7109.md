### No fixed number of cloud VM slots per user

##### Changed

- A user has as many cloud VMs as they launch, one per member. A launch takes the first free machine name of the user's (`aura-vm-<user>`, then `-1`, `-2`, …), reusing a name a destroyed machine left, or makes a new one. Before, only the first name was free and each further one needed an operator's `vm_slot_grants` row, so a second member was refused with `CAPACITY_EXHAUSTED` while the first machine slept. No new setting or environment variable is involved.
- `vm_slot_grants` rows are now spend authority only: any row, or write access to the linked GitHub project, lets an account launch, as before. A grant never limits or adds machines.
- `CAPACITY_EXHAUSTED` now only means a legacy machine whose member cannot be read blocks placement (a second machine for that member must not be made), with `next: contact_support`. A boxd machine without a reservation still keeps its name and is skipped, never adopted, and a member that already has a machine is still told to wake it.
- One start passes at most four names boxd holds with no reservation, then answers `CAPACITY_EXHAUSTED` listing them (`next: contact_support`), instead of reading boxd for the whole request. The old `/v1/cloud/vms` selection now passes such names too, rather than proposing the occupied one again.
- Launches need database schema 13 (migration 0013, applied at startup).

##### Fixed

- A launch just started is no longer swept by another member's start a moment later: it is dated when reserved, so it is swept only after ten idle minutes. Members launching side by side made this common.
- On the old `/v1/cloud/vms` path, a pinned name another start took meanwhile is refused as `VM_SLOT_OCCUPIED` (select again), not as an invalid request.
