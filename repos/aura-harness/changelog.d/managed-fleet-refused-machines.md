### Cloud agents come home when the managed fleet refuses their machine

##### Fixed

- A restart no longer hangs connecting to the cloud when aura-api's
  managed fleet refuses a placed agent's machine (403, as for every
  machine made with an older boxd key): the agent runs on this computer
  again, its machine isn't destroyed, and its chat says why. Before, the
  hub retried every 5 seconds forever and no cloud agent answered.
- A turn, wake or reconnect that meets such a machine brings the agent
  home and runs the message here, instead of showing "Waiting for
  sign-in" as if the model had refused it.
- Turning the footer switch to "Run on this machine" (or archiving) on
  such an agent uses the copy here, instead of failing with "Could not
  bring the agent back (it keeps running in the cloud)".
- Archived agents whose machine is gone or refused no longer stay in
  `placements.json` for good: after start the hub lets their placements
  go, keeping any saved patch. A machine still there is left to the sweep.
