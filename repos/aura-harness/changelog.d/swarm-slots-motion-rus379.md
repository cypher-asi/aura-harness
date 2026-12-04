### SWARM tab: work moves up the tree

##### Added

- SWARM's objects now hold their work as slots: an agent's open tasks and failed merges, the merge runner's running and waiting merges, and main's landed commits. When a piece of work changes objects, its slot glides to the new one with the app's fold motion: a finished task becomes a merge on the runner, a landed merge becomes a commit on main, and a failed merge goes back to its agent. In a terminal, SWARM lists main's commits and the runner's merges.
