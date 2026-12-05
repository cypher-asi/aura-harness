### The terminal's panel chrome is drawn through zui

##### Changed

- Panel frames, the rules between parts, the scrollbar, the header bars
  with their tabs, accent and buttons, the app header, the plan bar and
  the review bar are zui nodes painted into the terminal's cells; their
  lines join where they meet as before.
- Rows of text reach the cells through zui's line bridge, keeping every
  colour, mark and underline colour.
- The tab accent swipes on zui-kit's `TabsAccent`, and the desktop drags
  its dividers on zui-kit's `Divider`.
