### Cloud VM launch: one error model on the wire

First step of the cloud VM launch rebuild (`repos/aura-harness/docs/cloud-boot/`, phase B1). Nothing uses it yet, so launches behave as before.

##### Added

- New crate `aura-launch`, shared by aura-api and the Aura client: the request and response types of the coming `/v1/cloud/launches` endpoint, and `LaunchFailure`, the one value every launch failure will be. Each failure names its phase, a stable code, a server-written message, the next action and what cleanup left behind.
- Message templates that take only safe values (VM names, member codes, boxd status names, exit codes, masked log tails), so provider replies and tokens cannot reach a user-facing message.
- Golden JSON fixtures for every request, response and error code, which server and client tests both read. An app that meets a code it doesn't know still shows the server's message.
