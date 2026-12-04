### Tab style setting, and no notice border with the right panel's border off

##### Added

- Settings > Appearance has a Tab style row: Full (the whole tab, as
  before and the default), Bottom border (only the line under each tab,
  the shown one's in the accent) and None (no lines; the shown tab's
  label is in the accent). Every panel's tabs follow it, in the desktop
  app and the terminal. It changes at once and is kept in
  `~/.aura/appearance.json` as `tab_style` (`full`, `bottom`, `none`);
  a value this build doesn't know reads as Full.

##### Fixed

- With the right panel's border turned off, a notice under it still drew
  a line above it and a box around it. Now neither shows, and its words
  stay where they were.
