### Workflow nodes run in the cloud

##### Added

- A workflow node set to run in the cloud, the default, now does: its
  agent starts on a cloud machine of its own, as a cloud channel's
  member does, and its reply comes back to the run when its turn there
  ends. A node whose machine can't be had fails with the reason and
  never runs on this computer instead. Cancelling a run, or a node's
  timeout, stops its turn on the machine.
