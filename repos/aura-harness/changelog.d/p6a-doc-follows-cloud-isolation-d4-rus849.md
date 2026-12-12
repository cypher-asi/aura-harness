### The cloud plan follows the isolation design for the hub's sign-in

##### Changed

- `docs/aura-in-the-cloud.md`: the cloud hub holds no zID session. It
  signs in to aura-api with a hub grant and a key of its own, as
  `docs/cloud-isolation.md` decides (D3, D4), instead of a second zID
  password entry at activation. Revoking a hub, deactivating it and the
  user's activation steps say so.
