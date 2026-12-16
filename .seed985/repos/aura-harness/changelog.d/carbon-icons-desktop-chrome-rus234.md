### Carbon icons in the desktop title bars

##### Changed

- The desktop app's title bars draw IBM Carbon's icons instead of
  hand-drawn quads: `screen`, `tools`, `plug` and `archive` for the icon
  tabs, `maximize` and `minimize` for a panel's expand box, and `add`
  and `menu` for the tab bar's new-tab and side-panel boxes. The
  window's own minimize, maximize and close boxes are unchanged.

##### Removed

- `chrome/glyphs.rs`, the quad computer, wrench, plug, archive box,
  hamburger and expand corners.
