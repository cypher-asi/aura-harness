### A write gate on the local store

##### Added

- The local store can take a write gate, which the kernel's record
  appends ask before they write: a refused append writes nothing and
  fails as read-only, naming the agent and why. Records copied from cloud
  machines skip it. Stores also say why a new turn of an agent shouldn't
  start. Nothing installs a gate yet, so every mode works as before; it
  is the base of `AURA_DB_MODE=primary`.
