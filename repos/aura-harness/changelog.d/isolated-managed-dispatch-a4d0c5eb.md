### Wake the managed runner on its first queue read after handoff

The first pinned page could return a conflict while the standby processor was still waiting for its next lease poll. The page now wakes the processor for the staged epoch and still requires the exact live Git lease before serving the queue.
