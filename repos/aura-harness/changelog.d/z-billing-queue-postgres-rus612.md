### The merge queue tests z-billing's store against a real Postgres

##### Changed

- A z-billing test check gets the queue's throwaway Postgres, so the
  billing store's live tests run (`AURA_DB_TEST_URL`), and z-billing is
  built and tested without `--all-features`, as it has no features left.
  The queue's Postgres note now says "the live database tests" instead of
  naming aura-db alone.
