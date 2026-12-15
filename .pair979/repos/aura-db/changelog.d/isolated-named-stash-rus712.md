### Keep the database driver PostgreSQL-only

The database still uses SQLx pools, TLS and versioned migrations, but the dependency graph no longer resolves unused MySQL and SQLite drivers.
