### A dev server an agent starts no longer takes its machine's domain

##### Fixed

- A cloud agent that started a dev server on its machine (Vite on 5173,
  a gateway on 3000) could cut its node off: boxd sent the machine's
  domain to whatever last listened on one of its common ports, so every
  call the app made answered boxd's 502 while the node ran on. The turn
  kept reconnecting, failed with `stream failed: closed before the turn
  ended`, and then said the agent needed moving to a new machine. Every
  machine's domain is now pinned to its node's port: a new machine's as
  it is set up, one made before as its node is next claimed, and the
  merge queue runner's as it is claimed.
- A turn whose node answers on its own machine while boxd's proxy can't
  reach it pins the machine's domain back to the node and runs. It only
  says the agent needs moving when the domain already pointed at the
  node.
