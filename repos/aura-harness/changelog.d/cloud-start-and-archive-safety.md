### Keep cloud assignments queued until startup is confirmed

##### Fixed

- Coordinators can distinguish a queued cloud assignment from a running machine. They receive a notice if startup needs a manual retry, and can inspect the hold with `cloud_status`.
- Background archive recovery skips live channel coordinators and pauses when the database is in recovery. An outdated archive record can no longer authorize a managed recall in either case.
