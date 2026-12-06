### Workflow canvas: a dragged node glides, takes its edges along and snaps to the others

##### Fixed

- In the desktop app a node being dragged follows the pointer pixel by
  pixel. Before, the window asked for a new frame only when the pointer
  crossed into another grid cell, so the card jumped a cell at a time.
- A dragged node's edges re-route on every move instead of staying put
  and jumping when it was dropped. The routes it drops on are the ones
  shown during the drag. The terminal moves it a cell at a time, with
  its edges, and no longer draws a ghost beside the node left behind.
- A node grabbed just off its card no longer jumps to put the pointer on
  its border.
- Opening a workflow with thousands of nodes no longer looks every edge's
  nodes up one by one, and a drag moves only the node and its edges in
  the canvas's index, so large graphs stay quick while dragging.

##### Added

- Snap guides while dragging a node: it snaps to another card's left,
  right, top and bottom edges (lined up or flush beside it) and to its
  centre, across and down. The pull reaches a column across and half a
  row down at every zoom. The line it snapped to is drawn in the accent,
  dotted in the terminal, and when the centres line up only the centre
  line is drawn.
