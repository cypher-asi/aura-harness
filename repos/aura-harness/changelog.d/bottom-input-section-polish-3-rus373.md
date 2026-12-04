### The footer's YOLO opens a menu of the approval levels

##### Added

- The approval level at the left of the footer under the input (`YOLO`,
  `ASK` or `STRICT`) is a button, lit like the `local` and context
  buttons. A click opens a menu of the three levels with the current one
  marked; picking another switches the agent to it, as `/approval` does,
  and the button reads the new level. A pick, Escape or a click outside
  closes the menu. The menu is a reusable dropdown
  (`components::Dropdown`, `App::open_dropdown`) any button can open.

##### Fixed

- The footer counted each ` · ` between its parts as four columns rather
  than three, so it dropped a stat at the end that had room to show.
