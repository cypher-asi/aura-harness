### Coordinators read and release the merge queue's landing lease

##### Added

- `queue_lease`: a coordinator (or lead) reads its channel's landing
  lease in detail: holder and who that is (`this_hub`,
  `hub_other_session`, `cloud_runner`, `other_hub`, `unreadable`),
  epoch, last renewal, expiry, when it is free to take, whether its
  holder is `live`, `stale` or `expired`, whether it may be released and
  why not, the entries under test, and the releases made by hand.
- `queue_release_lease {reason}`: a coordinator releases a lease whose
  holder stopped renewing it (4 minutes without a renewal), so the next
  run starts at once instead of up to 12 minutes later. It is refused
  while the holder is alive, testing or idle, and when the lease is free
  already, saying why. It is the holder's own compare-and-swap release,
  so no two runs ever land. Each release is kept in the queue file with
  who and why, written to the swarm journal, shown on the QUEUE tab
  until the next landing and in `queue_status` (`lease_released`), and
  told to the owners of the waiting entries.

##### Fixed

- A queue waiting on another's lease says when it is free to take, not
  only when it runs out (`held by X until 00:45 UTC, free to take from
  00:47 UTC unless renewed`): the 2-minute skew margin is part of the
  wait, which read as a lease held past its expiry.
