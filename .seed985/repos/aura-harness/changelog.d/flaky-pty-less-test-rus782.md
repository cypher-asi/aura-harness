### The TERMINAL tab's less test no longer fails under load

##### Fixed

- The `less_pages_a_file_and_q_gives_the_prompt_back` test now waits for
  the shell's prompt after `q` before it types the next command. Before,
  on a busy machine the keys could reach the terminal while less was
  still quitting. If less still held the terminal, Enter never ended the
  line. If the tty echoed the keys before the shell printed its prompt,
  the output landed on the prompt's row. Either way the test timed out
  after 20 s, as in `git_ship`'s pre-ship check.
