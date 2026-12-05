### The code highlighting redraw test no longer fails on a loaded machine

##### Fixed

- `code_drawn_plain_is_drawn_again_in_color_once_another_thread_highlights_it`
  failed now and then in busy parallel `cargo test` runs with "and only
  once". The app it draws shows the FILES tab, which says "Loading
  files…" 150 ms of real time after its first frame and draws once more
  for it; when highlighting on the other thread took long enough, that
  moment fell between the test's last two ticks, and the extra redraw
  was taken for a second redraw of the code. The test now holds the
  loading waits still (`App::hold_loading_waits`), as the desktop tests
  do; what it checks is unchanged.
