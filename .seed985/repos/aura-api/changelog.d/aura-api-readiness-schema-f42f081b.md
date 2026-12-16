### aura-api readiness checks that sign-ins can run

`GET /health/ready` used to say `"database": "ok"` as soon as `SELECT version()` answered, while every sign-in failed with 500 `DATABASE_ERROR` on a database without aura-db's schema.

##### Changed

- Readiness also runs a sign-in's queries, read-only (a look-up of a user nobody is, rolled back), and reports `"accounts"`: `ok`, or the step that failed (like `find the user`), never the database's message. Either failing is a 503.
