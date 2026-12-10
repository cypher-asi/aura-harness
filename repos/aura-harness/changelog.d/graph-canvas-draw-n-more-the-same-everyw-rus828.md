### A card's `⋯ N more` line looks the same on every machine

##### Fixed

- The `⋯` that starts a card's `⋯ N more` line on the GRAPH canvas is
  now drawn as one of the window's own shapes: three dots across the
  middle of the cell. Before, it was written in Geist Mono, which has no
  `⋯`, so it came from whichever system font had it and looked different
  on each machine. The terminal grid in the window now draws `⋯` with the
  same shape.
- A test draws a card with hidden rows on the GRAPH canvas and checks
  that its `⋯ N more` line starts with that shape, not with text.
