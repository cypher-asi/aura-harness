### Cloud VM launches use the new launch API when it is there

Seventh step of the cloud VM launch rebuild (`docs/cloud-boot/`, phase B6).

##### Changed

- When the Aura API offers `/v1/cloud/launches`, a managed cloud VM start goes through it. The launch is started and advanced through its phases, its machine is checked exactly as before, and it is confirmed ready once the node is verified. A failed start is cancelled until its machine and reservation are confirmed gone. Against an older API, the old path runs as before.
- A failed launch shows the API's own message and next step, for example "The Aura node on VM `aura-vm-…` failed to start with exit code 1. … Try again.". Aura retries it by itself only when the API asks for a retry and nothing was left behind.
