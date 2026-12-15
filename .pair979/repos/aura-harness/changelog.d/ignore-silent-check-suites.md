### The merge queue no longer waits on GitHub app suites that never report

##### Fixed

- When the land step waits for every GitHub check (the target's required
  checks couldn't be read), it leaves out a check suite that is still
  unfinished with no check run 2 minutes after GitHub opened it. GitHub
  opens a suite on every commit for every installed app, and apps that
  run no check (render, cursor, vercel) left theirs queued forever, so
  every landing waited until its step was cut off. A pending suite is
  now named with its app: `check suite 130173558692 (vercel)`.
