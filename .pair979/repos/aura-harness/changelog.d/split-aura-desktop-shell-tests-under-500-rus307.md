### The desktop shell's tests are split so the file size check passes again

##### Changed

- The desktop shell's tests now live in `aura-desktop/src/shell/tests/`,
  one file per concern: frames, pacing, effects, the dock and streaming.
  Before, one test file had grown to 532 lines, past the 500-line limit,
  so `scripts/check_file_size.sh` failed on main. The tests are moved
  as they were, and none was dropped or changed.
