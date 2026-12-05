### The to-do drawer's hover and `less` tests are no longer flaky

##### Fixed

- `renderer::tests::todo_drawer_hover` compared frames drawn across a
  second boundary: a waiting merge's `~14 min` read `~13 min` once the
  clock ticked, which looked like the pointer moving text. The drawer
  now reads the time through the app (`App::unix_now`), which tests pin
  (`pin_clock`), and the merge tests build their queue at that time.
- `renderer::todo_drawer::tests::show_less::a_long_list_loads_as_it_scrolls_and_less_brings_back_its_count`
  (and the drawer's other whole-screen comparisons) failed under load
  once the FILES tab passed its 150 ms loading delay and said `Loading
  files…` mid-test. The drawer tests now draw every frame past that delay.
