### Delegate cloud work to the active hub

##### Added

- A fresh device sign-in can enable agent launches and access to an enrolled queue runner on the current cloud hub key. Every operation checks the live grant, account and private machine. The hub cannot transfer queue ownership.
- The hub client signs requests for the managed runner and picks up added permissions without a restart.

##### Fixed

- A runner can take one poll to observe its new Git lease. The API now waits up to 28 seconds for the first status page from that same installation before reporting an unconfirmed handoff.
- Preparing a verified idle candidate refreshes its GitHub access. Older nodes that reject the published workspace alias can retry staging once after the API verifies and repairs an unused checkout. The installed process and lease checks stay in force.
- A stale grant update cannot reverse revocation. Enabling orchestration preserves coordinator permissions previously granted by the operator.
- Retried launches check the original request before resuming. Cleanup acquires a lease only if the launch is still idle. A replacement VM cannot be reclaimed with an older generation.
- Creation and wake recheck spending permission. Losing that permission still allows sleep and cleanup. A changed machine identity or loss of isolation blocks a new claim.
- A hub that restarted during wake can recover through a generation check, node health check and fresh claim. Competing power changes and enrollments wait for the active lease.
