### The to-do drawer and the queue panel use standard list rows

##### Changed

- On the desktop, the to-do drawer and the queued-messages panel above
  the chat input are drawn at the same list pitch as the app's other
  lists. Their header, the "Finished to-dos" row and `Show less` are as
  tall as a list heading, and each line of an item is as tall as a line
  of a two-line list item, wrapped to-do titles included. Both keep the
  footprint they had, so they show fewer lines and `+N more` counts the
  rest. A terminal lays them out as before.
- The drawers' headers, "Finished to-dos" and `Show less` fill with the
  hover color while the pointer is anywhere on them, as other hoverable
  rows and headings do. The button under the pointer still lights too.

##### Fixed

- A drawer folding or opening on the desktop no longer jumps a few
  pixels as the click lands, when its rows sit between two borders.
