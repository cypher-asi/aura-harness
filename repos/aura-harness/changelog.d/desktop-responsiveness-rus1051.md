### Less desktop work behind other windows

##### Changed

- When the system reports that the desktop is covered, Aura keeps processing commands without drawing hidden frames. It requests a fresh frame on reveal.

##### Added

- Optional local stall snapshots correlate desktop timings with Linux host pressure. They do not change build limits or send data anywhere. See `docs/desktop-stalls.md`.
