### The desktop terminal's frame-at-once test no longer fails at random

##### Fixed

- `aura-desktop`'s `a_shells_change_asks_for_a_frame_at_once` passes on
  every run. It took the first wake after typing as the typing's own,
  but when the shell's prompt came before the window's first frame, that
  frame drew the prompt before its wake was heard, leaving a wake with
  nothing to draw. Hearing it rightly asked for no frame, and the test
  failed, in about 2 of 5 full-workspace runs on a busy machine. The
  test now hears wakes until one asks for the frame, still bounded and
  with no timer.
