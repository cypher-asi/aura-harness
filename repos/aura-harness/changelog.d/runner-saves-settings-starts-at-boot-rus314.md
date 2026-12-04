### The merge queue runner comes back on its own after a reboot

##### Added

- The cloud merge queue runner keeps its settings on its machine's disk
  and starts itself when its node starts. On a runner machine the node
  is now a systemd service, so a reboot, a wake from hibernation or a
  crash of the node brings the queue back and it carries on landing,
  without the app on your computer. Before, a rebooted runner had no
  queue until the app started it again. Giving the queue back (a
  release) drops the kept settings, so a runner that handed over doesn't
  take the queue back at its next boot.
