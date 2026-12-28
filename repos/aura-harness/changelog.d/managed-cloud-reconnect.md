### Resume cloud coordinators and members

##### Fixed

- A move to an existing cloud VM waits for the right node to wake and authenticate. First messages pick up the live model revision before requesting access.
- Aura can reconcile a stale model revision once when the API confirms it rejected the request before making changes and the same account or Gateway route is still selected. Aura never resends a submitted turn.
- A cloud coordinator can assign work to a new cloud member, follow up by code, manage its own members and inspect the merge runner. Cross-machine requests use the same member directory as messages.
- Pending work checks resume when the original member wakes. Idle machines can stay asleep.
