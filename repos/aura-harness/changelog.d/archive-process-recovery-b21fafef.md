### Test managed archive recovery across process restarts

A regression now copies a VM-only branch and uncommitted binary file, then checks that recovery keeps both and cancels only the verified allocation. A failed save or uncertain machine identity leaves the VM intact.
