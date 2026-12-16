### The desktop owns the side panels' pointer

##### Changed

- A hosted side panel's rows are left blank after the frame is captured.
  The desktop paints the view, takes a click, a hover, a drag, a menu
  and a copy from it, and a wheel over a panel scrolls by the rows the
  fingers traveled, keeping the fraction of a row. The terminal still
  draws its cells.
