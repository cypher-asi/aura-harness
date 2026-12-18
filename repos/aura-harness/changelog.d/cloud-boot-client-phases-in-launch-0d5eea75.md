### Cloud launch client phases

##### Changed

- A managed cloud launch runs its client phases in the launch module (`managed/launch/`): register, workspace sync, then a first command in the agent's workspace ("Checking the agent's workspace") before the launch is recorded ready, and `ready` carries the commit the workspace was seeded at. A failed register, sync or check names its step (`HUB_STATE_CONFLICT`, `WORKSPACE_SYNC_FAILED`, `SHELL_PROBE_FAILED`) and the machine is cancelled. Depends on B9 (#1142).
