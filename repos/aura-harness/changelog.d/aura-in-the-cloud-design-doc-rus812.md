### Design: Aura in the cloud, activated by zID

##### Added

- `docs/aura-in-the-cloud.md`: how Aura runs entirely in the cloud once
  the user signs in with zID, so the laptop can close and everything
  carries on: a build provider that makes every build in the cloud
  (`AURA_BUILD_SOURCE`, cloud by default), a cloud hub that owns channels,
  coordinators, todos, schedules and the merge queue view, devices that
  attach to it as clients, where each credential and piece of state goes,
  and thirteen phases with their tests, cost and what needs the user.
