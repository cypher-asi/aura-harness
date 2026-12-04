### The merge queue reads a check's log in one pass

##### Fixed

- The queue's log follower (`live/log_tail.rs`) splits what it reads into
  lines in one pass, not by draining each line from the front of the
  text: reading a 20,000-line check log takes 3.4 ms instead of 32 ms,
  and a 100,000-line one 14 ms instead of 187 ms (`docs/performance.md`,
  "Merge queue log follower"). The lines are exactly the same, including
  CRLF endings, partial last lines and reads that end mid-line.
