### Cloud VM launch: the launch router

Fifth step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B5a). Nothing serves it yet.

##### Added

- `aura-launch::routes`: the `/v1/cloud/launches` router (start, advance, ready, enroll, get, cancel, capabilities). It works with any way of identifying the caller, so aura-api and the client's tests serve the same router. The HTTP status of each answer follows its next action, the body carries the request id, and each request writes one log line.
- A launch store contract that both the in-memory store and aura-api's Postgres store must pass, and a fake backend that serves the router over the fakes.
- RUS1001's occupied-slot rules in `reserve`. A legacy machine with no member recorded is identified by its `aura.agent` label and never adopted, and its own member is told to wake it. One whose owner can't be read blocks the spare slots.
- Codes: `LAUNCH_NOT_FOUND`.
