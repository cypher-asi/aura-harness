### Why the merge queue runner needs its own GitHub App

##### Changed

- `docs/configuration.md` says why the runner can't reuse the agents'
  GitHub App: a ruleset's bypass list names an App, and every cloud
  agent machine pushes with a token from that App.
