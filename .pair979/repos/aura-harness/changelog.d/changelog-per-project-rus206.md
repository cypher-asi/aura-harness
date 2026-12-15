### Changelog fragments per project: harness and gateway

##### Changed

- The repo's two projects each keep their own changelog: the harness's
  `changelog.d/` and `CHANGELOG.md`, the gateway's `gateway/changelog.d/`
  and `gateway/CHANGELOG.md`. `git_ship` now also stops a branch that
  edits `gateway/CHANGELOG.md` instead of adding a fragment, and says
  which folder the fragment goes in; a release of one project (its
  changelog edited, its own fragments deleted) still ships.

##### Added

- `aura changelog --project harness|gateway` previews and writes one
  project's changelog, so a release of one never writes the other's.
  `aura changelog --check` checks both, and so does the repo test that
  catches an entry listed both in a fragment and in a changelog (#100).
