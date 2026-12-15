### The queue says whether aura-db's live tests ran

##### Changed

- An entry whose check runs aura-db's live tests now says so in its
  result and its PR's `aura/merge-queue` status ("postgres: aura-db's
  live tests ran on postgres:17"), as one that skipped them already said
  why. Before, a run against Postgres showed only "build and test
  passed".
