### A hub's client for its own grant: `aura-hub-client`

##### Added

- `aura-hub-client`, the hub's side of hub tokens, used by the harness
  by path and by aura-api's own tests: the hub's Ed25519 key (`0600`
  file), the exchange assertion, a DPoP proof on every call, the hub
  token kept until a minute before it ends, the heartbeat, and the
  device's calls (register the hub; grant, extend or revoke its key).
