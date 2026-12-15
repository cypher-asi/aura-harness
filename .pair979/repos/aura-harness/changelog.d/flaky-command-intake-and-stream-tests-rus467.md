### The command intake tests no longer fail on a busy machine

##### Fixed

- `commands_left_for_want_of_time_are_applied_next_in_order` and
  `what_happens_on_screen_between_frames_is_noted_once` queued several
  agent commands and took them with one `receive_commands`, then expected
  all of them applied. `receive_commands` stops after 4 ms of real time
  (always applying at least one) so a flood of commands holds up neither
  keys nor frames; when a busy machine paused the test for that long
  after the first command, the rest stayed queued and the test failed
  (`left: 1` at `command_intake.rs:39`, `left: 0` at `frame_notes.rs:191`).
  The app is right; the tests now take the commands with no time limit,
  and what they check is unchanged. Run back to back for four minutes
  beside 12 busy loops on 4 cores, the frame-notes test failed 18 of
  25,462 times before and 0 of 51,659 after; a zero budget reproduces the
  reported intake failure exactly before the fix and passes after.
