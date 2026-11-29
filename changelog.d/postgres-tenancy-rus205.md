### Tenancy for the Postgres database, and `aura db migrate`

##### Added

- `aura db migrate` applies the Postgres schema's versioned migrations
  that the database doesn't have yet. The first one adds organizations,
  users and memberships, with row-level security on each table. Nothing
  aura uses is stored there yet.
- Each user gets a personal organization the first time they sign in,
  so every row has a real organization.
- `aura db check` warns when it connects as a superuser or a role with
  `BYPASSRLS`, which row-level security doesn't bind.
