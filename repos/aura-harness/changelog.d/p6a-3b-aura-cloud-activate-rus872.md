### `aura cloud activate` makes your cloud hub

##### Added

- `aura cloud activate` makes your cloud hub on boxd, or finishes or
  refreshes it, in one run. It finds or makes the hub's private, isolated
  machine (never a second one) and puts the cloud build there: the hub's
  machine fetches it from the build provider, and nothing is uploaded
  from your computer. It then installs the hub's service and checks it,
  gives the hub its own `org`-kind boxd key once that key is shown not
  to reach the hub's machine, grants the hub's own key in aura-api,
  and restarts the hub. Any failed step stops the run and says why.
- `--admin-key-stdin` mints the hub's key with an org admin's boxd key,
  which stays on your computer. `--hub-key-stdin` takes a key you minted
  by hand when boxd won't let an API key mint one.
- Running it again is safe. It keeps the machine and build, gives the
  hub a new key and deletes the one before it.

##### Changed

- A cloud hub takes its boxd key only from the key file activation
  writes, never from its environment or the Integrations panel.
