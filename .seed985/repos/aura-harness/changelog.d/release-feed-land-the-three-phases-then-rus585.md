### The release feed is backed up to Postgres

##### Added

- The release feed's records are copied to the Postgres backup with the hub's other stores (`aura-store-shadow`'s `release_feed` store, table 42), and `aura db verify` checks them. Each record is one row keyed by its merge commit, so a pass that runs again writes nothing and a reclassified record replaces its row.
