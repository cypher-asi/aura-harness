### The FILES tab's wait runs on the frame clock

##### Fixed

- The FILES tab's wait before it says "Loading files…" is timed on the
  frame's clock (`App::frame_now`) instead of the system clock read
  partway through the frame: the wait starts at the time of the first
  frame drawn waiting, and frames drawn at one time show the same text.
  The message still shows after the same delay.
- `App::hold_frame_time` holds the frame clock still for tests that
  compare frames. The queue panel, flow golden, panel border, member
  rotation and context menu tests draw on it, so they no longer fail on
  a busy machine. Under a heavy parallel load, 105 of 200 runs failed
  before this change and none after.
