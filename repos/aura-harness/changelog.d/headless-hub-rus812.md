### `aura hub serve`: the hub with no UI

##### Added

- `aura hub serve [--dir D]` runs the hub (agents, channels, the cloud
  hub, workflows and schedules) with no window or terminal attached, as
  a service: it tells systemd when it is ready and pings its watchdog
  only while its event loop moves, so a stalled hub is restarted. A unit
  for it (`aura-hub.service`) comes with the cloud hub's machine
  (`docs/aura-in-the-cloud.md` P4).
