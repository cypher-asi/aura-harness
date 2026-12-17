### Cloud VM launch: sleep, wake and cleaning up after abandoned launches

Eighth step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B7).

##### Added

- `POST /v1/cloud/launches/{id}/sleep` and `/wake` act only on the machine the launch made. A wake answers `pending` until the node answers again. A machine that will not wake is kept asleep, never destroyed, and the failure says why.
- Each new launch first cleans up the account's abandoned launches: ones left mid-way for 10 minutes that never reached ready. It never touches the requesting member's own launch, a ready or sleeping machine, or any machine made before launch records.
- A launch whose machine was destroyed through `/v1/cloud/vms` is closed when its member next launches, so the member gets a new machine instead of the old record.
