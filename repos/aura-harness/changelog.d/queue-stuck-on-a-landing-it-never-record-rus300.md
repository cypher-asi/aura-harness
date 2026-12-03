### The hub records a run the cloud runner landed but never reported

##### Fixed

- A cloud runner that pushed an entry's merge to main and then stopped,
  before it saved the entry as merged, kept answering polls with it
  under test. The hub showed it "testing on the cloud runner" for good,
  and every entry behind it waited (q824 on 2026-12-03). The hub now
  checks each run it only mirrors against the target: one whose head is
  on the target, and which the runner still reports running a poll
  later, is recorded merged with the merge commit that landed it, its
  agent is told, and the queue moves on.
