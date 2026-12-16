### Owner-only VM comparison

##### Added

- Freshly signed-in owners can send `{"action":"diagnose"}` to `POST /v1/cloud/vms`. Unlike inventory, this accepts no target and returns only `comparison`: `match`, `mismatch` or `unknown`. No writer permission, node access or fleet credentials are needed by the client.
- A match requires the tenant's current reservation, provider instance ID and complete labels (including agent and install) to agree with the retained enrollment receipt. The reservation is checked again after the provider read. Conflicts block placement; missing proof, including older or unenrolled machines, stays unknown. A match is a snapshot, not authorization to recover a machine.
- Occupied bootstrap requests and failed inventory verification of a reserved slot return `VM_SLOT_OCCUPIED` so clients can distinguish occupancy from generic denial.
