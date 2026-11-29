### The merge queue no longer leaves an entry "testing" forever

##### Fixed

- A merge queue processor that panicked stopped landing until the app
  restarted, its entry shown "testing" for hours. It now starts again
  after a couple of seconds and reruns the entry in its place (it fails
  after 3 interruptions).
- An entry whose result couldn't be saved stayed "testing" and blocked
  every entry behind it. The next run now puts it back first.
- A hub that waits for its cloud runner's landing lease now puts back
  an entry it left "testing" when it starts, instead of only once it
  holds the lease.
- A check that runs past its time limit (`check_timeout_secs`, 60 min
  by default) fails its entry at once with "check timed out after N
  min" and the end of its output. Before, it was run again, and a hang
  could be taken for a broken main that parked the queue.

##### Added

- `queue_status` says since when and for how many minutes each entry
  has been testing (`testing_since`, `testing_minutes`, and
  `testing.since` / `testing.minutes` for the oldest).
