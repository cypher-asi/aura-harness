### Cloud builds are made on a build provider machine

##### Added

- With `AURA_BUILD_SOURCE=cloud` (the default), the app starts a build
  provider machine (`aura-builds-…`) for the source tree it was built
  from. When its cloud build is stale it asks the provider for it: a
  clean tree by its commit, a branch or dirty tree with a bundle of its
  local commits and its uncommitted changes, so machines start without a
  build upload from this computer even on a branch with changes. The boot
  fact `build source` says `provider` or `provider (delta)`. The provider
  wakes when asked and hibernates after 30 minutes idle; the merge queue
  runner stops building tips while it is up. Any failure falls back to
  the runner's cache, then to the pushed build.
