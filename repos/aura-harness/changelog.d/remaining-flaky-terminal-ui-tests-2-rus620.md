### Terminal wheel gestures and chat jumps use a clock tests can hold

##### Fixed

- Wheel input still starts a new gesture after a 200 ms pause. Tests can now advance to that boundary without waiting for the machine. Chat jump flashes, plan reveals and to-do timers draw at the frame's timestamp.
- The large-graph drag test counts index work instead of timing it: dragging through the same viewport costs the same with 2,000 or 20,000 nodes. The queue day-heading fixture no longer changes its golden as the calendar advances.
- Under heavy parallel load, 86 of 96 full terminal unit-test runs failed before the clock fixes, and none of 192 failed afterwards. No golden screens were re-recorded.
