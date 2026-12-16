### Reading records back from Postgres (read mode)

##### Added

- `AURA_DB_MODE=read` does everything `shadow` does, and the terminal
  and desktop app read agents' records (opening an agent, its chat, the
  side panels and lists) from the Postgres copy, for the entries this run
  has verified there. Each agent's whole record is compared once per
  start before it is trusted; any failed sync drops it until it is
  compared again. A timeout (500 ms), a database error or a row that
  doesn't open to the local entry reads the local store instead, and a
  timeout or error pauses Postgres reads for 30 seconds. Everything is
  still written locally; the kernels and `aura -p` read locally. The
  default stays `off`.
