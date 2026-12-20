### Cloud members on additional VM slots

##### Fixed

- A cloud member placed on any VM slot after the account's first (`aura-vm-…-1`, `-2`, …) no longer fails at `sync_files` with "workspace upload returned HTTP 403". The node now accepts every canonical slot name for workspace seeding and managed work recovery, using the same name rule as the hub. VMs made from the next published node image pick this up; no app rebuild is needed.
