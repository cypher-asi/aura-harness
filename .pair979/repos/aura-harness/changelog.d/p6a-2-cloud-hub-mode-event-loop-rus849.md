### A cloud hub runs no agent itself

##### Security

- A hub started with `aura hub serve --cloud` never runs an agent in its
  own process. A new channel's coordinator and every member, leads
  included, wait for a cloud machine of their own, and any other agent
  is placed on one when work first reaches it. Work that still reaches
  the local runner is refused, and the agent's chat says why. Asking for
  a member to run here, `/local`, a chat's local terminal, the merge
  runner's Stop and landing merges locally are all refused with "This
  hub is in the cloud; it runs no agents itself" (or its merge
  equivalent). No merge queue processor starts on a cloud hub, because
  landing runs a project's build and tests. A hub on your own computer
  behaves as before.
