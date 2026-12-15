### Render Network for cloud agents

##### Added

- Cloud agents now get Render Network's tools. Reads and spending run on the app (the hub) with its token, limits and spend ledger; uploads and downloads run on the cloud machine, which asks the app only for presigned links, so the token never reaches the machine. On a machine there is no message when a transfer ends: the agent polls `render_network_transfer_status`. A machine running an older aura is told to update. Like the rest of Render Network, this waits on a backend for Render's API (`docs/render-network-and-vault.md`, phase R4).
