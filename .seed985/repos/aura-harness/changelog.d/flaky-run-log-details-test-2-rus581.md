### LOG tab, chat and notice fades run on the frame clock

##### Fixed

- The LOG tab's and the chat's fade-in, and the notice under the right
  column, are drawn on the frame's clock (`App::frame_now`) instead of
  the system clock read partway through the frame, so a frame shows the
  same colours however long it took to draw. A notice's border starts to
  move on the first frame drawn after it was posted.
- The run log, notice link and notification tests no longer fail on a
  busy machine: their first screens and fade colours no longer depend on
  how fast the test thread runs. Under a heavy parallel load, 114 of 200
  runs failed before this change and none after.
