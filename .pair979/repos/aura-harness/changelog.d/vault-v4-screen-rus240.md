### The VAULT screen

##### Added

- The VAULT screen (`docs/render-network-and-vault.md`, phase V4), in the terminal and the desktop. "Vault ›", pinned under the Integrations list, opens it in that app's place. It lists every vault entry with its status dot (ok, expiring, expired, unused for 90 days), and its kind, integrations, access, cloud delivery, last use and fingerprint muted, never its value. "+ Add secret…" opens the vault's menu: Add (API key, token, username and password, secret), Audit of every entry, Rekey vault… and back. An entry's menu rotates it, sets its integrations, its access (all agents, none, or channels picked by name) and its cloud delivery, shows its audit, copies its value after its name is typed, and deletes it. Values typed in are masked; a value copied out goes straight to the clipboard and is never drawn. Adding or rotating an integration's key runs its health check first, as Connect does.
