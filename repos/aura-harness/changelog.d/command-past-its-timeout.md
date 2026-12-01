### A command past its timeout ends, and one that stays stuck stops the turn

##### Fixed

- A foreground command's timeout now covers reading its output after the
  shell exits. A background process that kept a pipe open used to hold
  the call open with no deadline, so a command given 30 seconds could
  sit for minutes. The call returns at the timeout with what it printed,
  and says to start a server or watcher with `background: true`.
- The stall sweep stops a foreground command still registered after its
  timeout. If it is still there on the next sweep, the member's turn is
  cancelled and its coordinator is told, so the work is handed back
  instead of sitting until someone asks.
