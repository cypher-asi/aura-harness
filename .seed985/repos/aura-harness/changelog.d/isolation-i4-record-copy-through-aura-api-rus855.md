### A cloud hub needs no DATABASE_URL

##### Security

- A cloud hub copies its record and stores through aura-api with its hub
  token, as its own writer, and refuses to start with a `DATABASE_URL`
  (`docs/cloud-isolation.md` I4). It copies in shadow mode only.

##### Changed

- The shadow sync writes through `aura_store_shadow::Remote`: Postgres
  (`PgRemote`, as before) or aura-api. A domain's tables now land one
  transaction per table.
