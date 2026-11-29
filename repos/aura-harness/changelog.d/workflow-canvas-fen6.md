### A workflow's canvas: edit its graph, see its runs

##### Added

- A workflow opened from the WORKFLOWS tab fills the chat column with
  its canvas: the ignition (schedule, webhook or event) as a
  double-bordered card, each agent node with its permanent agent, its
  placement and the run's status. Nodes are dragged, connected from
  their port and deleted; the canvas pans and zooms, in a terminal
  through three detail levels. The wheel pans and zooms and never
  selects. An edge into the ignition, a self-edge, a duplicate or a loop
  is refused.
- The right column lists the workflow's runs; a run opens its log, step
  by step in the order they ran, with a link to each agent's chat; a
  selected node shows its settings.
- The canvas pieces (`aura_ui_terminal::canvas`) know nothing of how
  they are drawn: pan and zoom, a bucketed index for hit-testing and
  drawing only what is visible, edge routes, selection, drag and
  connect.
