### Subagents nested under their member in MEMBERS

##### Changed

- A channel member's subagents now show nested under it in MEMBERS while
  they work, as PROJECTS shows an agent's spawns: in the tree lines from
  the member, named by their subtask with their code at the right, their
  current step on the row below. Before, a member started folded over
  its subagents, and while it worked its spinner hid the `▸`, so they
  never showed. They leave once they finished and the hub archived them.
  A click on the member's `▾` still folds them away, and it spins while a
  folded subagent works. Terminal and desktop alike.
- The MEMBERS highlight stays on its member as subagents come and go
  above it; on a subagent that finished, it moves to the member that
  spawned it.
