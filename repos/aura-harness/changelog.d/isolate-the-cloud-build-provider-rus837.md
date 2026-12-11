### Cloud builds run in a jail, and only attested builds are adopted

##### Security

- The build provider and the merge queue runner no longer run the build
  of a commit as the node's own user. Each build runs as the `aura-build`
  user in a systemd sandbox: no sudo, the node's home, cache and git
  credentials hidden, a read-only system with only the build's own folder
  writable, no docker socket, and an environment built from nothing. The
  toolchain and crates are fetched first, with nothing of the tree's
  running; the build itself has no network. Requested builds and builds
  of the target's tip keep separate warm caches.
- The node attests every build it keeps with a key builds can't reach,
  and the hub adopts only attested builds: an index entry a build wrote
  is never taken.
- The build provider reads GitHub with its own read-only
  (`contents: read`) token, minted from the same GitHub App, instead of
  the agents' repository secret, which is detached from an existing
  provider.
- A hub's source delta for the provider refuses files whose names look
  like keys or credentials (`id_rsa`, `*.pem`, `.netrc` and the like),
  and the provider refuses a delta that writes one.
- The provider's git runs no repository hook or fsmonitor.
