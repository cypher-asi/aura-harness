### The stop button shows only in the Chat view

##### Changed

- While a task or agent runs, the stop button at the input's bottom
  right now shows only in the CHAT view. The TERMINAL view no longer
  shows it, and its prompt takes the whole row, with no gap where the
  button was. Ctrl+T still stops a running command there, and Ctrl+C
  cancels. Switching back to CHAT brings the button back, and it still
  stops the run. This holds everywhere the CHAT/TERMINAL switch appears:
  task and agent runs, channels and channel members.
