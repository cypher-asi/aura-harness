### A cloud hub without a boxd key says why it places nothing

##### Changed

- A cloud hub that has no boxd key of its own now says aura-api makes
  hubs without one for now (boxd lets no API key mint keys), so it places
  no machines, instead of pointing at `aura cloud activate`. It logs the
  same when it starts. `docs/aura-in-the-cloud.md` records the two
  decisions (C33, C34) and the Vercel key swap.
