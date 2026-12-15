### The queue checks that its Postgres's published port answers from the host

##### Changed

- When a queue check's throwaway Postgres (`.aura/queue-postgres.sh`)
  runs on a published loopback port (off Linux, or when the engine
  rejects the socket's mount), that port must now answer from the host,
  where the live tests connect, and not only from inside its container.
  A VPN or firewall that drops the host's traffic to Docker's network
  lets Docker's proxy take each connection and never answer, so every
  live test waited out its pool's 30 seconds and failed, and the queue
  held a healthy main as broken. Now the live tests skip and the entry's
  result says why: `postgres: postgres:17 is up, but 127.0.0.1:<port>
  doesn't answer from this host (a VPN or firewall dropping its traffic
  to docker's network?)`. `AURA_QUEUE_PG_HOST_SECS` (default 15) is how
  long it may take to answer.
