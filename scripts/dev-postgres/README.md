# Local Postgres for development

The harness normally points at the canonical Postgres on PlanetScale. For
local testing, run your own:

```sh
docker compose -f scripts/dev-postgres/compose.yaml up -d
```

Then put this in the repo's `.env` (gitignored) or `~/.aura/.env`:

```sh
DATABASE_URL=postgres://aura:aura@127.0.0.1:5432/aura
```

Check it:

```sh
cargo run -- db check
```

It prints the server's version. The database listens on `127.0.0.1:5432`
only, and its data is kept in the `aura-dev-postgres` volume across
restarts. `docker compose -f scripts/dev-postgres/compose.yaml down -v`
removes the container and its data.

The live test of `aura-db` runs against it when the URL is set:

```sh
AURA_DB_TEST_URL=postgres://aura:aura@127.0.0.1:5432/aura cargo test -p aura-db
```
