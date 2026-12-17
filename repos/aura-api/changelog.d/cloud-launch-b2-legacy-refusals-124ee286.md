### Cloud VM refusals say why

Second step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B2).

##### Changed

- A refused `/v1/cloud/vms` request keeps its old `error.code` and status, and now also carries the launch failure's `phase`, `message`, `next`, `cleanup` and `request_id`, with the new code as `launch_code`. The message is server-written from safe values only, such as the VM's name, never boxd's reply or the request's input.
- A member that already has its VM is now logged as stage `member_placed` instead of `reservation_occupied`; the old code `VM_SLOT_OCCUPIED` is unchanged.
- `/v1/cloud/vms` request logs carry `protocol = 0`, so the API can tell when old-path launches stop arriving.

##### Added

- `GET /health/ready` reports a `launch` field: whether boxd and the release store are configured. It never changes the readiness status.
