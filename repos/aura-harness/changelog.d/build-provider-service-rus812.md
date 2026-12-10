### The cloud build cache builds what a hub asks for

##### Added

- A node whose machine has a build provider spec
  (`/home/boxd/aura-builds/provider.json`) keeps a mirror of origin
  fetched and builds requested commits, including a commit with a dirty
  tree's source delta on top and commits only a bundle holds, before the
  target's tips. A hub asks by writing a request into the cache's
  `requests/` folder and reads the outcome back; builds are keyed by
  commit, delta and folder (`BuildKey`) and keep their toolchain's
  fingerprint. The hub side and the provider's machine come next
  (`docs/aura-in-the-cloud.md` P2b).
