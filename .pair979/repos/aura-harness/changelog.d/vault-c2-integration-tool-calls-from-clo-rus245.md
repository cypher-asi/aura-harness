### Cloud agents' integration calls: the node's side (C2, part 1)

##### Added

- Integration tools that run on the hub for cloud agents, the node's half (`docs/render-network-and-vault.md`, phase C2). The run request carries the tools as `AgentCapabilities::hub_tools`; a cloud node offers them to its agent and sends each call to the hub as the new `IntegrationCall` mesh frame, answered by `IntegrationResult`. No credential reaches the machine. A call fails with a plain message, and is never repeated, when the app isn't running (no hub socket within 10 s), when the app is older than the node, when the socket drops mid-call, or when the hub doesn't answer in time. The hub's side lands in part 2.

##### Changed

- `NODE_PROTOCOL` and `MESH_PROTOCOL` are now 2: the hub updates an older node before giving it a turn, or refuses the turn with "aura on … is older than this app".
