### Design doc for Render Network and a secrets vault

##### Added

- `docs/render-network-and-vault.md`, a design doc (nothing built yet).
  It covers what Render Network offers today: its job API exists but
  needs approval from Render and is undocumented, and there is no SDK,
  CLI or job MCP. It proposes a native `render-network` integration with
  spend limits and background transfers, and a vault crate for API
  keys, tokens and usernames and passwords, kept in the local store and
  copied to Postgres. It sets out the phases, risks and the decisions
  the user needs to make.
