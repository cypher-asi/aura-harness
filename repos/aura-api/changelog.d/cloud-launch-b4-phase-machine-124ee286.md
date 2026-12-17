### Cloud VM launch: the phase machine

Fourth step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B4). Nothing serves it yet.

##### Added

- `aura-launch::phases`: a launch runs as short phases (authorize, preflight, reserve, create, boot, node, plans, claim, secure, and cleanup), each of which looks before it acts and records its result with one compare-and-swap under a lease. A killed request or a lost reply is therefore safe to run again. Cleanup retries until the machine and its reservation are confirmed gone, and only ever destroys a machine carrying the launch's own generation.
- The `Provider` and `LaunchStore` traits the phases run on, and fakes for every test layer: a provider with scripted faults (refusals, timeouts, lost replies, killed requests), an in-memory store with the database's rules, a scripted node and a hand-driven clock.
- Tests for every phase, plus the interrupt-anywhere test: a lost reply or a killed request at any provider call still ends with one ready machine or with nothing left.

##### Changed

- `LaunchFailure::request_id` is a boxed string, so the value stays small enough to return from every phase.
