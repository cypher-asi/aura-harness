### The left panel's tabs are back

##### Changed

- The agents panel (top left) has its tab bar again, in place of the
  HOME title: CHANNELS, PROJECTS, AGENTS and WORKFLOWS as labels (CHN,
  PRJ, AGT and WFL on a narrow bar), then ARCHIVE's box, INTEGRATIONS'
  plug and BENCH's tools as icon tabs against the right border, on the
  terminal and in the desktop app. The icons are the shared Carbon ones
  (`Icon::Archive`, `Icon::Plug`, `Icon::Tools`): a terminal writes them
  through `App::icon`, and the desktop draws Carbon's outlines centred
  in square boxes, as it does HOST's computer. A tab lights, hovers and
  swipes its accent as before, and Alt+1..7 keep their numbers.
- The sections stay under the bar. A click on a tab opens its section,
  the same as a click on its heading, so the shown tab and the open
  section are always the same list, and the pointer over either shades
  both.

##### Added

- Back from their removal: `AgentsTab::LABELLED`, `ICON_TABS`, `ICON_TAB`, `icon` and `layout`,
  `App::set_agent_tabs_area`, `PaneChrome::lead_icon_tabs`,
  `header::bar_end_led` and `Tabs::lead_icons` in the terminal UI, and
  `TabStrip::lead_icons`, `TabStrip::icons` and `TabStrip::place_icons`
  in the desktop app, with the tests of the bar's layout, its icon tabs
  and the Carbon icons centred in their boxes. The desktop's chrome tests
  move to `chrome/tests/`, the agents bar's in `agents_bar.rs`.
