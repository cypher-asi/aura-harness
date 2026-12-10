### aura-api applies aura-db's migrations itself

Nobody had the deployment's `DATABASE_URL` to run `aura db migrate`, so sign-in on a fresh database failed with 500 `DATABASE_ERROR`. aura-api now brings the schema up to date itself.

##### Changed

- The first request on each instance that needs the database applies aura-db's missing migrations (`aura_db::migrate_serialized`): a read of `_sqlx_migrations` when all is applied, otherwise one transaction under an advisory lock, so concurrent cold starts apply each migration once, also behind Neon's pooler. Success is remembered per instance; a failure is retried on the next request.
- `/health/ready` reports `"accounts": "migrate: the database role can't create tables"` when the role in `DATABASE_URL` may not create aura-db's tables, without the database's message.
