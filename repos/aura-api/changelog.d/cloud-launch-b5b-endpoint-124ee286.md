### Cloud VM launch: the endpoint, served dark

Sixth step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B5b). No client calls it yet, and existing machines are untouched.

##### Added

- aura-api serves `/v1/cloud/launches`, with callers signed in through ZID. Launch phases run against boxd and the launch record lives in Postgres. Its `account_vms` rows are shared with the old `/v1/cloud/vms`, so each path sees, wakes and destroys the other's machines.
- Machines the launch path makes carry the same labels the old path checks. The node is claimed with the client's own token, and recovery enrollment can run again, using a bearer derived per machine from the hub signing key.
- `Accounts::schema_version`, which launch preflight reads.

##### Changed

- The old path's recovery provisioning takes its bearer and node token as arguments; its behavior is unchanged.
