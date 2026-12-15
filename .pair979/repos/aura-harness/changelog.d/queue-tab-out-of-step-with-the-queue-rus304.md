### The QUEUE tab lists merges in the same order as `queue_status`

##### Fixed

- The QUEUE tab listed merges by when they were queued, newest first,
  while the coordinator's `queue_status` lists them by when they last
  changed. An entry queued long ago that the cloud runner was testing,
  or had just landed or failed, sat below every entry queued after it,
  often a long run of cancelled ones, and so looked missing from the
  tab. The tab now lists the merge that changed last first and groups
  merges under the day of that change, as `queue_status` does
  (`MergeEntry::changed_at`, shared by both). A waiting entry's place
  in line stays on its last line and in `IN FLIGHT`.
