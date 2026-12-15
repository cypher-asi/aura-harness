### A test keeps the merge queue's git from running password prompt programs

##### Fixed

- The merge queue's git runs no askpass program, so a missing GitHub
  login holds the queue at once instead of waiting on a prompt nobody
  answers. A test now sets a prompt program in the repo's own git config
  and fails if the queue's git ever runs it, so removing that guard can
  no longer pass unnoticed.
