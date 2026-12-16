### The hub's copy of the merge queue no longer drifts from the cloud runner's

##### Fixed

- A cancel, requeue, prioritize or unpark made while the cloud runner
  can't be reached (its machine asleep, or no runner linked yet) is no
  longer lost. The hub makes it on its own copy and keeps it in its queue
  file, so an app restart keeps it too, and the next poll the runner
  answers sends it before the hub mirrors the runner's queue. Before, the
  hub showed such an entry cancelled while the runner woke and ran it.
  A cancel that reaches the runner after it already ran the entry is
  undone on the hub, which then shows what the runner did.
- An entry the runner reports merged now shows as merged on the hub, and
  is announced as merged, even when the hub's copy said it failed or was
  cancelled. Before, the hub kept showing `failed, cancelled by
  coordinator` for a push that was on main.
