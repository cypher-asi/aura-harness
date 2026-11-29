### The UI stays smooth however many agents run, and whatever they do

##### Changed

- The terminal shows what changes on screen up to 60 times a second
  instead of 20, so a reply streaming into the chat moves smoothly.
  Spinners keep their pace, and frames space out when they take long.
  With 200 agents streaming code, tool output, mail and long replies,
  the terminal drew 2.7 times as many frames, each cheaper (half of
  them under 0.9 ms instead of 1.5 ms), and keys showed as quickly as
  before.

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
- Switching to an agent whose chat holds long code, resizing, or a
  reply that shows a long block at once no longer holds the UI up
  while the code is colored. Code over 2 KiB is colored on another
  thread: it shows without colors for a moment and is colored in place
  when that is done. With 200 agents streaming code, tool output, mail
  and long replies while the window is resized, 99% of frames took
  under 8 ms instead of 493 ms, and a key showed within 14 ms instead
  of 687 ms.
- Mail between agents no longer slows the UI down. Each message used
  to list the INBOX tab's threads again, from up to 2,000 messages,
  even with the tab closed; now they are listed when the tab is drawn
  or used, at most once a frame. With 200 agents mailing each other,
  mail took 30 ms of the UI's time over 10 s instead of 2.8 s. With
  16 busy processes on 8 cores, a key now shows within 18 ms at p99
  instead of 542 ms.
- A burst of updates from the agents no longer holds up keys or
  frames. The terminal and the desktop app applied every update
  waiting before they looked at input or drew again, up to about 4,000
  of them in the terminal and 5,000 in the desktop app. Now they apply
  4 ms of updates at a time and keep the rest for after the next key
  or frame.
- The input keeps its cursor while an agent works. It disappeared from
  the moment a message was sent until the reply ended, though the input
  takes what you type all along. The terminal also draws each frame as
  one update, so in terminals that support synchronized output the
  cursor no longer jumps about or restarts its blink while anything on
  screen streams.
