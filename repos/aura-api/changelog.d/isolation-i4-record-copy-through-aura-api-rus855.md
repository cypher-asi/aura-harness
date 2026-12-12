### A cloud hub's record copy goes through aura-api

##### Added

- `POST /v1/hub/records/{op}` (hub token, scope `hub:records`): a cloud
  hub's record copy, sealed bodies and digests, written with aura-db in
  its user's tenant as the hub's own writer (`docs/cloud-isolation.md`
  I4). aura-db's record rules answer by name (409 `NOT_WRITER`,
  `OUT_OF_ORDER`, `CHAIN_BROKEN`, `SPLIT_BRAIN`; 400 `INVALID_BATCH`);
  aura-api's own tables are out of reach. The wire is
  `aura-hub-client::records`, shared with the hub.
