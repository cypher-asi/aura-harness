### The Workflows app is now called Flows

##### Changed

- The agents panel's tab reads `FLOWS` (`FLW` when narrow) in the
  terminal and the desktop window, and everything the app says follows:
  `Search flows`, `NEW FLOW`, `No flows yet.`, `Pick a flow on the left
  to open it.`, `A flow has no chat`, `Flow created`, the run history's
  empty text and the deleted-flow notice.
- Messages that reach the screen from the app and the flows core say
  flow too: a canvas's problems (`the flow has no ignition`), `the flow
  can't run`, `A flow needs a name`, and the notice a node's agent gets
  (`Flow nightly: Review`).
- The rename is what the user sees only. Modules, types, files
  (`canvas/workflow/`), store tables and keys, ids and
  `AURA_GITHUB_APP_WORKFLOWS` keep the workflow name, so saved flows
  load as before.
