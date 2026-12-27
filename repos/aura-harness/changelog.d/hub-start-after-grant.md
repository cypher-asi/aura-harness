### Desktop cloud moves and runner reconnection

##### Fixed

- Reconnecting to a cloud merge runner checks its queue and Git ownership without draining local work or repeating the transfer.
- Moving a coordinator checks whether its old machine still exists. A failed move stops before hub activation. Selecting Cloud again for a placed coordinator retries only its hub.
- Hub setup waits for credentials before starting the service and confirms readiness. Placed coordinators can take work during hub startup.
- The desktop now shows the same live boot console for coordinator moves, merge runners, members, wakes and hub activation. It shows the operation in progress and its time limit, and reports a failed launch while cleanup runs.
- Selecting Cloud immediately acknowledges the click, including during startup. The move waits for reconnection in the same console. The desktop indexes agent lookups and leaves archived worktree cleanup to the background service.
- Managed moves check the primary VM directly. The launch API checks the remaining reservations during allocation. A retained machine still requires full inventory verification. Temporary conflicts retry the same reservation without repeating Git preparation.
- A pending merge runner connection keeps checking in the background without repeating the Git transfer.
- Cloud services can start on a fresh VM without a log directory. The desktop reads the journal for new nodes and keeps file logs available for older ones.
