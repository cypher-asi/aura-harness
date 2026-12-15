### Revoke a cloud hub

##### Added

- `/cloud revoke-hub` says what it does; `/cloud revoke-hub confirm`
  (or `aura cloud revoke-hub --yes`) revokes the cloud hub's grant at
  aura-api with your own sign-in, hibernates its machine with this
  device's boxd key, and lists what to rotate by hand: the hub's boxd
  key, the GitHub App key, plan sessions and integration secrets
  (`docs/cloud-isolation.md` I9).
