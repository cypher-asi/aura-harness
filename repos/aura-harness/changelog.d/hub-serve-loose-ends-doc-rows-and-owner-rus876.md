### The hub's door owner is tested in both modes, and the docs say who holds the `hubs` row's session

##### Changed

- `aura hub serve --listen` picks its door owner in one place: a cloud
  hub (`--cloud`) lets in only its grant's user and never a zID session,
  and a desktop hub lets in the zID account it is signed in with. Tests
  now cover both, including a cloud hub with no grant and a desktop hub
  with no session.
- `docs/cloud-isolation.md` marks the gap "`aura hub serve --listen`
  needs a zID session on the hub" fixed (q1577), and
  `docs/aura-in-the-cloud.md` says the `hubs` row's `session_id` is the
  zID session that registered the row, not one the cloud hub signs in
  with.
