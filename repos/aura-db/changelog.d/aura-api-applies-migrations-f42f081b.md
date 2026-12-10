### aura-db can migrate safely from many service instances at once

##### Added

- `migrate_serialized`: brings the schema up to date for a service that migrates its own database. It does nothing past one read when every migration is applied; otherwise it applies the missing ones in a single transaction holding `pg_advisory_xact_lock`, so concurrent runners apply each migration once, even behind a transaction-mode pooler where sqlx's session lock could leak. It returns `SchemaState` (`Current`, `Migrated`, or `Unverified` for a role that can't read `_sqlx_migrations`), and an error whose `what` is `NO_CREATE_PRIVILEGE` when the role may not create tables.
- `migrate` moved to the new `schema` module, unchanged.
