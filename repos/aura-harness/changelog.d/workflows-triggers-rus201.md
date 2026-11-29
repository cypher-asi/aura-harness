### Workflows start on webhooks and app events

##### Added

- A workflow whose ignition is a webhook starts on a POST to
  `http://127.0.0.1:{port}/hooks/{hook_id}` with its secret as a bearer
  token, the JSON body as what fired it. It listens on this computer
  only. Each webhook has its own secret, shown once when it is made
  (only a hash is stored); calls without it, to unknown hooks, over
  64 KiB, or more than 10 a minute are refused, as are calls while the
  workflow is disabled or its last run is still going.
- A workflow can start when something happens in the app: a channel
  post, an agent's turn ending, or another workflow's run ending,
  narrowed by channel, project, workflow or text. Its own work never
  starts it again: its node agents' turns don't count, and a workflow
  never starts on its own run ending.
