### The placement switch opens a menu; cloud turns say "Working"

##### Changed

- A click on the local/cloud switch at the right end of the footer
  opens the standard menu with "Run on this machine" and "Run in the
  cloud", the current one marked `current`, instead of flipping at
  once. Picking one moves the agent on screen as `/local` and `/cloud`
  do. A switch that shows a move, or another user's agent, opens no
  menu and says why.
- Once a cloud machine takes a turn the footer's status reads
  `Working`, not `Working in the cloud`; the switch beside it already
  says where the agent runs.
