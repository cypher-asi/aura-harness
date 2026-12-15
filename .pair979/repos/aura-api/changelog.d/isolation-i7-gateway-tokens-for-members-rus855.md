### Gateway tokens for a hub's members

##### Added

- `POST /v1/hub/gateway-token` (hub token, scope `hub:gateway`): a
  15-minute token for one agent's turn on its machine, with `aud`
  `aura-gateway`, `sub` the user and `agent` the agent, signed with the
  hub-token key published at `/.well-known/jwks.json`
  (`docs/cloud-isolation.md` I7). aura-api takes it nowhere itself.
