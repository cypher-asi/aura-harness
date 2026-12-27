### Cloud coordinator recovery

##### Fixed

- Closing a connected desktop leaves the hub running. Cloud planners and assignments stay remote during reconnects, and a refused machine leaves work queued for an explicit retry.
- Moving a coordinator back to the desktop puts the hub to sleep only after the last coordinator returns successfully.
- Deferred work keeps its order through placement loss. A late completion cannot discard another assignment, and a required manual retry survives a restart.
