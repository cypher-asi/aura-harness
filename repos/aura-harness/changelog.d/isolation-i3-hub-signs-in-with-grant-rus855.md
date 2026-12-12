### A cloud hub calls aura-api with its own grant, not a zID session

##### Added

- `aura hub key` makes the hub's own Ed25519 key
  (`AURA_HOME/hub/hub.key`, `0600`) and prints its public half;
  `aura cloud grant-hub --key ...` grants it from a device with the
  user's fresh zID sign-in; `aura hub granted --hub-id --user` keeps what
  the hub calls aura-api as (`docs/cloud-isolation.md` I3).

##### Security

- `aura hub serve --cloud` refuses to start with a zID session on disk,
  lets in only its grant's user at its door, and beats to aura-api every
  minute with a 15-minute hub token bound to its key.
