### TERMINAL tab test waits for each program before typing to it

##### Fixed

- `pty_terminal::the_terminal_tab_runs_a_real_shell_and_keys_reach_it`
  no longer fails now and then on a busy machine whose `/bin/sh` edits
  its line (bash). It used to type `started` right behind `cat`. While
  the shell still had echo and line mode off, those keys reached cat
  without being echoed, and the screen showed `started` and then
  `arted`. The test now waits for the shell's prompt, and for output the
  shell prints once it has handed the terminal back, before it types the
  next line. `clear_empties_the_tab` waits for the prompt the same way.
