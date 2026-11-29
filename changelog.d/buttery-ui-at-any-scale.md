### The UI stays smooth however many agents run, and whatever they do

##### Changed

- The app's own work (the event loop, the agents' turns, reading and
  saving records) now runs 3 nice levels below the UI instead of 10,
  and the commands agents run (`run_command`, build verification, the
  merge queue's checks) still start 10 below it. With 16 busy processes
  on 8 cores and 200 agents, an event waits 0.2 to 1 ms for the loop at
  the median instead of 4.5 ms, and under 10 ms instead of 37 ms at
  p99. `AURA_RUNTIME_NICE` sets the new level (see
  `docs/configuration.md`).
- A UI event waiting for the event loop is taken before anything else
  that waits, so what you do is answered first.

##### Fixed

- A long code block streaming into the chat no longer slows the UI
  down as it grows. Each of its lines is highlighted once, where the
  whole block was highlighted again for every chunk. With 200 agents
  streaming blocks of up to 2,000 lines, 95% of frames took under
  5.5 ms instead of 248 ms, and twice as many were drawn. A reply that
  finishes keeps the layout it streamed with instead of being laid out
  again from the top.
