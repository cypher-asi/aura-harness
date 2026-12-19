### No fixed number of cloud VM slots per user

##### Changed

- Migration 0013 lifts the 0 to 63 bound on `account_vms.ordinal` and `vm_launches.ordinal`; only the `smallint` type bounds them now. `reserve_member` reserves any free ordinal with no `vm_slot_grants` row, so a user's second member gets a new machine instead of a refusal. `vm_grants` stays, as spend authority only.

##### Fixed

- `reserve_launch` writes the launch's `lease_until_ms` when given (`NewLaunch::lease_until_ms`, no lease owner), so a launch just reserved is not stale at once.
