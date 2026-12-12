### The README says the `hubs` row's `session_id` comes from the caller's token

##### Fixed

- The Hubs section of the README described `session_id` as "the zID
  session the hub signs in with", sent in the body. aura-api keeps the
  zID session of the caller's token and ignores the body's; a cloud hub
  signs in with its grant, not a zID session.
