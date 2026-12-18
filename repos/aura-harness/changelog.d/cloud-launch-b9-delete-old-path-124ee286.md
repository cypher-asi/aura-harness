### Cloud VMs launch only through the new launch API

Phase B9 of the cloud VM launch rebuild (`docs/cloud-boot/`). It is built ahead of its two landing conditions: 14 days of API logs with no launch below protocol 1, and a passing smoke run on the deployed API. So it lands only when both hold.

##### Changed

- A managed member VM launches only through `/v1/cloud/launches`. Against an API that doesn't offer it, the launch fails saying the API must be updated, instead of falling back to the old path. An API that doesn't answer is reported as unreachable, retried, and asked again next time.
- Cancelling a start now only cancels a launch this app started in this run. Any other machine is left untouched.

##### Removed

- The old select, bootstrap and diagnose client path, its receipt checks, and the `SlotOccupied`, `UnconfirmedBootstrap` and `SelectionUnavailable` errors, with their tests.
