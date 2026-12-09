### CI runs every push to main again

##### Fixed

- CI's concurrency group gives each push to main a group of its own.
  With one group for main, a landing's run waited for the one before
  and GitHub cancelled the waiting run when a newer landing came, so
  some of main's commits got no checks. A PR's new push still cancels
  its run on the old commit.
