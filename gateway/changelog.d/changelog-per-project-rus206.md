### The gateway's changelog fragments are checked

##### Added

- A test of the gateway's own (`aura-gateway-core`) fails when a
  `gateway/changelog.d/` fragment has no `### ` title or repeats an entry
  already under `[Unreleased]` in `gateway/CHANGELOG.md`, so a change to
  the gateway alone is checked too. `aura changelog --project gateway`
  assembles the fragments at release time.
