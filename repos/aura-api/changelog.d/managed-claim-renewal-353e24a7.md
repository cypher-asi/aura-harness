### Claim a launched machine's node again

##### Added

- `POST /v1/cloud/launches/claim` gives the node of a member's launched machine a new token, for an app that restarted or whose claim ran out. The launch is found by member for the signed-in owner; the machine must be the one the launch made and be running. `GET /v1/cloud/launches/capabilities` answers `"claim": true`.

##### Fixed

- A launched node's claim lasts one day instead of one hour. Nothing renewed the one-hour claim, so every launched machine stopped answering its app an hour after it started.
