### Desktop tests no longer depend on how fast the machine is

##### Fixed

- Three aura-desktop pixel-comparison tests (the cursor blink, the
  maximize box hover and the ATTACHED strip slide) failed under a
  loaded parallel `cargo test`. The desktop test stage runs on a
  made-up clock, but the terminal UI it draws still timed the chat's
  and the FILES tab's loading waits on the real clock: once a test took
  more than 150 ms of real time, a later frame said "Loading files…" or
  "Restoring after restart…" and no longer matched the first. The stage
  now holds those waits still (`App::hold_loading_waits`, hidden, for
  tests), and the strip test lands its thumbnail, decoded on a thread
  of its own, before it compares two frames.
