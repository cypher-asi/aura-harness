### Secrets vault: the store (phase V1)

##### Added

- `aura-store-vault`, the hub's secrets vault, kept in two new column
  families of the local store, `vault` and `vault_audit`. It holds API
  keys, usernames with passwords, tokens and other secrets, each with a
  label, a policy and a cloud delivery setting. Nothing uses it yet:
  integration keys move into it in phase V2.
- Each value is sealed twice: under a vault key, then under the store
  key. The sealed value carries its entry's name, version and kind, so
  a value row copied from another entry or an older version is refused.
  Replacing the vault key (`rekey`) makes every older copy unreadable.
- Integrations may use an entry only when its policy names them and
  allows the agent or its channel. Only the user and the hub may change
  entries. Revealing a value needs its name typed to confirm.
- An audit log of creates, rotations, updates, deletes, uses, reveals,
  refusals and rekeys. It never holds a value, only an 8-character
  fingerprint. Uses within a minute merge into one row with a count,
  and rows are kept 90 days.
- Limits: 1,000 entries, values up to 8 KiB, and names of 1 to 128
  characters from `a-z`, `0-9`, `.`, `_` and `-`. A store opened without
  a key keeps the vault in memory for the session and writes no row.

##### Changed

- `Access` (which agents and channels may use something) moved to
  `aura-core-types`. `aura-engine-integrations` re-exports it, so its
  callers don't change.
- `docs/render-network-and-vault.md` records the 8 open decisions as
  taken with their recommendations, each marked **Chosen** so it can be
  changed.
