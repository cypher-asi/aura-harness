### Design: cloud isolation of hubs, members and aura-api/db

##### Added

- `docs/cloud-isolation.md`: how aura-api and its database, each user's
  hub, each member machine, the build provider and the merge queue
  runner are kept apart. It covers the trust zones, what each holds and
  may reach, what a compromised member or hub gets, today's gaps with
  file references, and ten ordered steps (I1 to I10) to close them. The
  decisions: one hub per user per org; no hub holds a key to aura-api or
  the database; hubs use short hub tokens, bound to their own key, that
  aura-api exchanges for a revocable grant, so a hub needs no zID
  session; members talk only to their hub.
