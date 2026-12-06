### A dropped merge queue lock is free at once

##### Fixed

- The merge queue's file locks (the processor lock and the queue file's
  lock) are now released the moment their holder drops them. Before, a
  lock was only released when its file closed, and a process another
  thread was starting at that moment (`git`, `gh`, a check) kept a copy
  of the file until it started running, so the lock stayed held for a
  moment longer. A new processor could then find a free queue taken and
  skip it, and `store::tests::one_processor_holds_the_lock_until_it_drops_it`
  failed now and then in busy test runs. Dropping a lock now unlocks it
  first (`flock(LOCK_UN)`), whatever copies of the file still exist.
