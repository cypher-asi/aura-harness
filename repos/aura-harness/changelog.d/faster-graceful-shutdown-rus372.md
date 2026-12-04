### Quitting is fast, and leaves nothing running

##### Fixed

- Quitting the app while an agent's command was running (a `cargo test` the model started, or a command typed in a chat) took about 10 seconds. The quit waited 5 s for the turn, which never ends while its command runs, and then 5 s more for the thread the command was on. In the terminal, the command could also keep running after the app had gone. Quitting now kills the foreground commands of every agent at work, as it already did for background commands, so the same quit takes under 50 ms and leaves no command behind.
- The desktop app's supervisor now sees the app exit at once instead of at its next 250 ms check, so an idle quit takes about 20 ms instead of 255 ms.
- Once the window has closed, the desktop no longer takes the session's updates. Before, an update could hold the session's shutdown until its time limit ran out.

##### Changed

- The steps of a quit now run at the same time. The saved inbox's write starts at once, while the turns and the merge queue stop. Once the turns have ended, the Processes tab is saved and the run traces are written up together. A power-menu Shut down or Restart checks the build alongside them.
- At quit, a run trace that has not changed since its last turn was written up is no longer rewritten. The ones that did change are written up in parallel.
- The waits are shorter: 3 s for turns to end at quit (was 5 s), 5 s in a power-menu stop (was 15 s), 1 s for leftover threads (was 5 s). A quit now also has a hard limit of 6 s from the window closing to the process exiting, so one stuck part can't keep the app, and its database lock, alive. The saved inbox and the kills of agents' commands are always waited for.
- Every quit logs a "Shutdown steps" line, and writes a `shutdown` record to the swarm journal, with each step's time.
