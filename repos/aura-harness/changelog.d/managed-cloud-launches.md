### Managed cloud agents confirm ownership and readiness before use

##### Fixed

- A lost launch reply now retries the same request within a time limit. An API outage no longer switches a launch to the older provisioning path.
- The hub checks that the launch owns the node token and confirms readiness before making the agent available. A delayed cancellation cannot remove a replacement with the same machine name.
- When startup fails during cleanup, Aura keeps the original failure and reports what still needs cleaning up.
- A lost wake response triggers one status read. A renewal must match the original installation, release and node build.
