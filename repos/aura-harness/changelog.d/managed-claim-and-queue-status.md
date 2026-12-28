### Verify the node after wake and distinguish a push from a merge

##### Fixed

- Managed agents wait for a usable claim before selecting a model. Reserving work can no longer turn a failed claim into a ready VM.
- The cloud boot check now verifies authenticated reads before and after sleep, with a new claim on wake.
- Coordinators can check their own cloud machine with `cloud_status`.
- Git tools report branch publication separately from queue acceptance. Only the hub can confirm a queue entry, and the runner must still test and land the change.
