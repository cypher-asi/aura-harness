### The desktop overview zooms: desktops scale down into the row and back up

##### Changed

- In the desktop app, opening the overview (the box left of the tab
  bar's `+`) now shrinks the desktop you're on from the whole window
  into its slot in the row. The other desktops slide in from the sides,
  shrinking with it as they fade in. Before, a backdrop faded in over
  the desktop and only the accent outline shrank.
- Picking a desktop, or closing with Esc, Enter or the box, grows the
  chosen desktop back out of its own slot to fill the window.
- Closing while the overview is still opening, or opening it again
  while it closes, now turns round from where it got to instead of
  jumping to fully open or closed.
- The scaling runs in the GPU's shader. Each frame of the motion reuses
  the quads already painted and moves two rectangles, so it lays out,
  shapes and uploads almost nothing. Edges and text are averaged per
  pixel, so thin lines fade rather than flicker as they shrink.
