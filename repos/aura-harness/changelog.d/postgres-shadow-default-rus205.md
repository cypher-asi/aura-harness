### Shadow is the default Postgres mode

##### Changed

- With a database and a zOS sign-in, aura copies to Postgres without
  `AURA_DB_MODE` being set. `off` turns that copy off. When the variable
  is unset and the copy can't start, aura stays local and does not warn.
