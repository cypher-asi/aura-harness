### The merge queue's live view and list show what the runner does

##### Fixed

- A run that just started on the cloud runner no longer reads as stuck
  for many minutes with the previous run's last lines. Its live view
  counts from its own start. The hub also opens the runner's live feed
  again when the runner restarts or the feed goes silent for a minute,
  and a reopened feed no longer repeats lines.
- Landed entries are listed once. The hub no longer takes back finished
  entries it has archived when the runner lists them again, and a page
  lists each copy already in the history once.
- An entry that failed on the runner and was queued again there now
  waits, runs and lands on the hub too. It no longer stays failed on
  the hub while the runner refuses a requeue because it merged.
