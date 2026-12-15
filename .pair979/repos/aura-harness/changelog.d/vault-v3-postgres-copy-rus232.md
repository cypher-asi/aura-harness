### Secrets vault and spend ledgers in the Postgres copy (phase V3)

##### Added

- The shadow copy now copies the secrets vault (`vault_entries`,
  `vault_audit`) as stored. Values stay sealed under the vault key, and
  the key's own rows are never read or copied, so the copy opens only on
  the device that wrote it. A `rekey` there makes every older copy
  unreadable.
- Render Network's spend ledger is copied too (`integration_spend`),
  one row per job, so the month's spending limit can follow you once
  primary mode covers these stores.
- `RocksStore::family_values_where`, which reads only the rows a filter
  keeps and never opens the rest.
