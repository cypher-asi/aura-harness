### Integration keys move into the vault (phase V2)

##### Changed

- Integration credentials are now kept in the local store's secrets
  vault, one entry per integration (`integration.<id>`), instead of
  `integrations/secrets.sealed`. Nothing changes in the Integrations
  panel.
- On the first start, the keys in `secrets.sealed` are moved into the
  vault: each is written, read back and compared, and only then is the
  file renamed `secrets.sealed.migrated`, which is kept for one release.
  If the move fails, the file stays in use and the next start tries
  again.
- An agent's tool call reads its integration's key through the entry's
  policy, and a refusal is audited. Every use and change is audited
  without the value.
- `aura cloud status` and `aura cloud setup` read boxd's key from the
  vault beside the running app, read-only.

##### Added

- `Vault::open_read_only` in `aura-store-vault`. A `UseContext` without
  an agent stands for the user's own Test or Connect.
