### WORKFLOWS behaves like the other apps

##### Changed

- A workflow's row is its name with how many steps it has at the right
  (`7 nodes`), and how its last run went under it (`last run ok · 5
  minutes ago`, `never run`). What starts it and when it runs next are
  in the main area, in its title and while its canvas opens. The
  terminal and the desktop both.
- Coming to WORKFLOWS opens the highlighted workflow, else the last one
  listed, as soon as the list is in. A workflow just made opens once
  listed, and one deleted gives its place to the next.
- Leaving WORKFLOWS for CHANNELS, PROJECTS or any other app keeps the
  open workflow as it was, and coming back shows it again. Before, its
  canvas and runs stayed on screen over the other app, took its keys
  and pointer, and the desktop kept drawing the canvas there. An agent
  put on screen from WORKFLOWS (a run log's `open chat`, a
  notification) brings PROJECTS forward with it, as from BENCH. The
  open workflow is kept for the run only, as BENCH's view is.
- WORKFLOWS has no keys or hints of its own: the input and the chat no
  longer list `n new · r rename · c duplicate · x delete · e on/off · g
  run` (keys that did nothing), and Esc no longer closes the open
  workflow. Its rows' clicks and menus do everything, and the canvas
  keeps its editing keys (Delete, the arrows, `+` and `-`, Esc back to
  the runs).
