### WORKFLOWS in the agents panel, and ARCHIVE as an icon

##### Added

- A WORKFLOWS tab in the agents panel (Alt+7) lists every workflow on
  two rows. The first has a status dot, the name, what starts it
  (a schedule, a webhook or an event) and when it runs next. The second
  shows how its last run went, when, and how many steps it has. `n`
  makes a workflow, `r` renames it, `c` duplicates it, `e` turns it on
  or off, `g` runs it now, and `x` deletes it once you answer `y`. Enter
  or a click opens it in the main area, where its canvas will be drawn.
  Until the workflow engine lands, workflows last only for the session
  and can't run yet.

##### Changed

- ARCHIVE is now an icon, `📦`, at the end of the agents panel's bar
  next to INTEGRATIONS' `🔌` and BENCH's `🔧` (the desktop app draws a
  lidded archive box). Its tooltip says "Archive", and Alt+5 still opens
  it. Left and Right move through the tabs in the order the bar draws
  them, from INTEGRATIONS too, where they used to stop.
