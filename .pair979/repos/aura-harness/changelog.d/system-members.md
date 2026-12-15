### MEMBERS shows the whole fleet, the app's own workers included

##### Added

- A channel's MEMBERS lists its system members after its agents: the
  `merge-runner` (code `MQ`), which tests and lands the channel's
  merges, and the `supervisor` (code `SV`), which starts the desktop app
  again after a crash or a freeze. Each row says how it stands: where
  merges land and how many wait or land now, or in red why they wait
  (the cloud runner can't be reached, the target is broken); whether the
  supervisor watches, and how often and why it started the app again.
  The merge runner's row opens the QUEUE tab. Neither has a chat, can be
  mentioned or be given work.
