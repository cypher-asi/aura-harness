### Drive a hub on another machine: `aura desktop --hub`

##### Added

- `aura hub serve --listen ADDR` opens a door desktops attach to over a
  WebSocket (`/v1/hub/wire`, the new `aura-ui-wire` frames), letting in
  only the zID account the hub is signed in with, checked with
  `aura-zauth` and again every minute. One desktop drives at a time; a
  new one takes over and the old one is told.
- `aura desktop --hub URL` drives that hub instead of running one here:
  it is replayed the commands it missed (the last 4,096), reconnects by
  itself when the link drops, and quitting the window leaves the hub and
  its agents running.

##### Security

- Nothing a desktop sends through the door starts a process on the hub:
  a typed command (`!command`) and a chat's TERMINAL shell are left out
  of the wire and refused again by the door. The attached desktop shows
  the command as failed, saying why.

Built by RUS812; shipped by RUS834.
