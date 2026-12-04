### Spinners keep turning while the machine is busy

##### Fixed

- On the desktop, spinners and the ring beside a running task stood still,
  crawled or seemed to turn backwards while the machine was busy. A frame
  drawn late made up every step it had missed, and a whole lap of steps
  brought the spinner back to the glyph it already showed. Each frame now
  moves the animation on a step or two however late it is, so a spinner
  slows down on a busy machine but never stops.
