### Keyed rows

##### Added

- `keyed_rows` (migration 0003): the small stores of Phase 5, each row a
  sealed body and a keyed digest under its natural key, per writer and
  kind, partitioned by org and under row-level security. `put_keyed`,
  `delete_keyed`, `keyed_rows` and `keyed_digests` read and write them;
  `Table` names the kinds (`agents`, `projects`, `registry_meta` so far).
