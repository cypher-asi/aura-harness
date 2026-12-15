### The hamburger slides the right column, in every section and app

##### Changed

- The hamburger slides the right column out over 150 ms, easing out
  (the tab swipe's timing), and the main panel slides over into its
  room; a second press slides both back. The column keeps to the right
  edge and the left column stays put. It slides the same in PROJECTS,
  CHANNELS with a channel open, AGENTS, ARCHIVE, an open workflow and
  BENCH on an agent, on the desktop and in a terminal. The layout is
  redone only on the frames the slide is drawn on, and a press during or
  after it lands on the panel drawn there.
- Whether the right column is open is one state for the whole window:
  every section, Profile and Settings, and every window tab share it
  (`App::side_column_open`, `App::set_side_column_open`). A channel no
  longer keeps its own.
- `/record`, `/files`, `/inbox`, `/members`, `/policies` and `/repo`
  open a closed column at once, with their panel alone in it.
- `App::side_sliding` says when a front end should keep drawing;
  `App::settle_side_slide` ends a slide at once for tests.

##### Fixed

- In a terminal, the header's hamburger did nothing in Profile and
  Settings.
- In Profile, Settings and a section with nothing open (INTEGRATIONS,
  CHANNELS or AGENTS with nothing picked, BENCH showing a benchmark),
  the hamburger could only "show" the column: it undid an expanded chat
  and brought back panels hidden in PROJECTS. It now flips the shared
  state and leaves the screen as it is.
- Hiding the right column in a channel left it shown in PROJECTS, and
  the other way round.
