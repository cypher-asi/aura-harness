### Protect cloud launch and grant updates from concurrent changes

##### Added

- Launch lease acquisition can require an inactivity cutoff in the same write. Existing callers keep the ordinary lease operation.
- A transaction can lock one existing keyed row before comparing and updating it. Grant changes use this to detect concurrent revocations.

##### Fixed

- The launch record rejects any attempt to replace a previously recorded VM instance ID.

No schema migration is required.
