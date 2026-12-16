### The chat's loading wait and the status row's swipe run on the frame clock

##### Fixed

- The chat's wait for its history, before it says "Loading…", is timed
  on the frame's clock (`App::frame_now`) from the first frame drawn
  after the switch, instead of the system clock read while drawing. That
  first frame never says it is loading, and frames drawn at one time say
  the same. The message still shows after the same delay.
- A member's status row swipes from one step to the next on the frame's
  clock too, as its rotation already did.
- The archive, wheel, chat-wait and hosted-icon tests no longer fail on a
  busy machine: under a heavy parallel load, 43 failures in 200 runs of
  those modules before this change and none after.
