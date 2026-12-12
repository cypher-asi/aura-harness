### Members talk only to their hub

##### Security

- A cloud member takes mail only from its hub, with the node token: the
  project's shared mesh token is gone (each claim gets one no other node
  holds), the directory names no peer's domain, and every message goes
  through the hub (`docs/cloud-isolation.md` I5).
- The hub refuses mail whose sender its machine doesn't hold or didn't
  spawn, an agent id it doesn't know included.
