### Workflows: the core types

##### Added

- A new `aura-core-workflows` crate holds what a workflow is: a versioned
  graph of one ignition node (a schedule, a webhook, an app event or
  "run now") and agent nodes, each an instance of a permanent agent with
  a prompt template, a placement (cloud by default), a model, a timeout
  and retries. It checks a graph before it runs (one ignition, no
  dangling edges, no loops, a sequence for now) and fills prompt
  templates from the ignition and earlier nodes' outputs. Runs and their
  step-by-step log have their types too.
- The UI and the session have their workflow messages
  (`UiEvent::Workflow`, `UiCommand::Workflow`). Until runs land the
  session lists no workflows and refuses the rest with a message; see
  `docs/workflows.md`.
