### The thread CPU clock test no longer fails in a busy test run

##### Fixed

- `this_thread_is_seen_on_a_cpu_and_its_clock_moves` spins until its
  thread has run 1 ms on a CPU (giving up after 30 s), not for a fixed
  5 ms of wall time. In a full parallel `cargo test -p aura-app` run the
  thread could wait for a CPU through most of the 5 ms and fail now and
  then. A failure now reports both its time on a CPU and its time waiting
  for one.
