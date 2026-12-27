### Cloud coordinators can follow a managed merge queue independently

##### Changed

- A cloud hub discovers the existing runner for a checked-out GitHub project
  and mirrors its queue, holds and finishes even before the first local push.
- Managed agents can publish task branches through the hub's scoped GitHub
  grant. Git credentials stay on the hub.

##### Fixed

- Failed submissions remain visible and retry without opening a second
  landing path. Restarting a hub preserves the runner's manual pause.
- Delayed runner pages and duplicate submissions preserve newer branch tips. A refused branch cannot block the rest. Cloud followers no longer consult desktop GitHub credentials.
