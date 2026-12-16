### Workflows canvas: menus, pins, run button and borders

##### Added

- Right-click menus on the workflow canvas, on the app's one context
  menu: "Add agent" on the empty canvas puts the agent picked where you
  clicked; a node offers Edit, Duplicate, Disconnect and Delete; a wire
  offers Delete.
- Wires are dragged from a node's out-pin to another node's in-pin, in
  the accent while dragging, snapping to a pin they may end on. A drop
  anywhere else does nothing.
- A Run button at the top right of the canvas starts the workflow and
  shows Starting…, Running (with Stop), Succeeded, Failed or Cancelled.
- Eight icons in the kit (Carbon `flash`, `in-progress`,
  `checkmark--outline`, `misuse--outline`, `pending`, `circle-dash`,
  `dot-mark`, `caret--right`): `Icon::Ignition`, `InProgress`,
  `Succeeded`, `Failed`, `Pending`, `Idle`, `Pin` and `WireEnd`.

##### Changed

- Workflow nodes on the desktop have a one-line border in the card
  colors, the accent when selected; the ignition's doubled border is
  gone.
- Every mark on the canvas is a kit icon: the node's, its placement, its
  run status, its pins and each wire's head, in the desktop and the
  terminal alike.
- A wire is made only pin to pin: a drop on a node's body no longer
  connects.
