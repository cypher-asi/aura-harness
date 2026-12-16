### The cloud hub runs as its own locked-down user, in cloud mode

##### Added

- `aura hub serve --cloud` runs a hub as a cloud hub, and refuses to
  start from a build that has the `local-shell` feature (the terminal
  PTY and the preview tunnel). `aura hub build-features` prints the
  build's features, which a desktop checks before it trusts a cloud hub.

##### Security

- The cloud hub's systemd unit now runs `aura hub serve --cloud` as the
  system user `aura-hub`, which has no login shell and no sudo, under
  systemd's sandboxing (no new privileges, no capabilities, a read-only
  system, no `/home`, writes only to its data and log folders). Before,
  it ran as the machine's login user, who has passwordless sudo.
- Setting up a new channel's repo runs git with hooks, fsmonitor,
  submodule recursion and the `ext::` transport turned off, so a
  repository's own programs never run there.

##### Changed

- `docs/aura-in-the-cloud.md`: the cloud hub runs in the same boxd org
  as the agents' machines (no hub org, no `BOXD_HUB_ORG` or
  `BOXD_HUB_API_KEY`). It is a private, isolated machine; the hub's own
  boxd key is an `org`-kind key that reaches only the org's shared
  machines. The doc lists which security rules relied on a separate org
  and what keeps each now, and says the hub never holds a service key to
  aura-api or the database.
