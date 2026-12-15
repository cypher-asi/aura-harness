### App shell leftovers: the local laptop, heading counts, dead title-bar icon code

##### Added

- `Icon::Laptop`, IBM Carbon's `laptop` (U+10F01F, appended so no
  codepoint moves; `💻` in a terminal, two columns like the cloud's mark).
  `scripts/gen_carbon_icons.mjs` now drops a path `translate` of a
  hundredth of a unit or less, as Carbon's `laptop` has, and still
  refuses anything larger.
- `ListHeading::count` and `ListHeading::with_count`: the shared list
  heading ends in how many items its list holds, one column in from the
  right border in `muted` on its fill. A label too long for the row is
  cut, never the count; a heading being renamed shows none.

##### Changed

- The footer's placement switch marks a local agent with the laptop,
  `💻 local`, instead of the house the dock's Home app uses.
- The left panel's section headings draw their count through
  `ListHeading` rather than painting it over the row, so a long label is
  cut instead of the count being dropped.
- CHANNELS' group headings end in how many listed channels the group
  holds, folded or not, and a channel's MEMBERS headings ACTIVE and
  ARCHIVED end in their member counts, the same on the terminal and the
  desktop.

##### Removed

- The title bars' lead icon tabs, which only the old agents tab bar fed
  (ARCHIVE's box and the INTEGRATIONS plug before BENCH's wrench):
  `PaneChrome::lead_icon_tabs`, `Tabs::lead_icons`, `bar_end_led`,
  `BarEnd::leads` and the `HostTab` impl for `AgentsTab` in the terminal
  UI, and `TabStrip::lead_icons` and `TabStrip::icons` in the desktop
  app (`TabStrip::place_icons` is now `place_icon`). HOST's computer is
  the one icon tab, as before.
