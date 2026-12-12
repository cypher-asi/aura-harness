### The runner's and the build provider's node tokens last a day, and renew without cutting the queue

##### Security

- The merge queue runner's and the build provider's node tokens stop
  opening anything after 24 hours, as agents' do
  (`docs/cloud-isolation.md` I6). The hub claims a running one again
  after 20 hours; a sleeping one is claimed at its next start.
- Every re-claim of a runner swaps the new token into the client the
  hub's runner link already holds, so a renewal, or a start that finds
  the runner running, no longer cuts the link. A call that raced the
  claim and was refused with 401 is sent once more with the new token.
