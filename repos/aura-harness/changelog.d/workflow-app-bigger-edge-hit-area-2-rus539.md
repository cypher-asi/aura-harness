### Workflow canvas: edges, pins and drops forgive a near miss

##### Fixed

- Grabbing, hovering and dropping on the workflow canvas no longer needs
  the exact cell. An edge is grabbed within a row of its wire (two
  columns beside a stretch down), a pin within a row and a half, and a
  wire being drawn ends on the node whose in-pin is within two and a
  half rows or whose card is within a row. The reach is the same on
  screen at every zoom, where before a pin shrank to a quarter of a cell
  zoomed out. A right click takes the same reach, so a near miss opens
  the edge's or node's menu.
- Where targets overlap, the nearest wins: a pin before the card it sits
  on, the card before an edge, and of two close edges the nearer one.
  Zoomed far out, the middle of a card still moves the node.

##### Added

- An edge can be moved to another node: press near the in-pin it ends
  on, drag and let go on or near the new node. Let go anywhere else and
  it stays where it was.
- Hover feedback on the canvas: the edge a press would take is drawn
  brighter, and the node a wire being drawn would end on lights its
  border and in-pin in the accent. Nothing lights over a node the graph
  would refuse, such as the ignition or a second edge to the same node.
