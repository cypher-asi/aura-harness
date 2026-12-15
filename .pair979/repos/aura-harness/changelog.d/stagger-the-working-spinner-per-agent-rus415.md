### Busy agents' spinners no longer turn in lockstep

##### Changed

- The spinner beside a busy item in the left panel (projects, channels,
  bench and a channel's members) now starts at its own point in its lap,
  set by the item's id, so a column of busy agents looks varied instead
  of showing the same glyph at once. An item keeps its point across
  redraws and reorders, and the spinner turns at the same pace with the
  same glyphs as before. On the desktop each starting point has its own
  held mark, so the per-frame retouch stays as cheap as it was.
