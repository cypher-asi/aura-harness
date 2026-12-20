### Cloud members stay reachable after an hour and after an app restart

##### Fixed

- A member on a managed cloud machine no longer becomes unreachable one hour after its machine started, or for good once the app restarts. The app holds the token that opens the machine's node in memory only, and on a managed slot it had no way to give the node a new one (turns failed at `claim` with "operation unavailable for managed slots"; checkpoints and `cloud_status` reported "no matching authenticated managed node"). The app now asks the Aura API to claim the node again, when it holds no token and every twenty hours.
- A managed member's row no longer shows a node update failure. The app tried to upload its own build to the slot on every turn, which a managed slot refuses; it no longer tries, since such a node runs the release pinned at launch.

##### Changed

- This needs the Aura API that serves `POST /v1/cloud/launches/claim`, and the rebuilt, restarted app. Machines that are already running need nothing done on them.
