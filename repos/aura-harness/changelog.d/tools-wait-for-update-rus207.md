### A turn right after a machine's update gets its commit tools

##### Fixed

- A cloud machine updated to the hub's build could still start its next
  turn without its commit and ship tools: when the turn began while the
  update was finishing, the tools were decided from the build the node
  reported before its restart. The turn now waits for an update under
  way. Each turn's start logs the machine's build, the hub's build and
  whether its commit tools are on.
