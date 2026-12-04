### SWARM tab: a channel's swarm as a tree

##### Added

- An open channel's chat panel has a SWARM tab after CHAT and TERMINAL. It shows the channel's swarm as a tree on the same canvas as GRAPH, so it pans and zooms the same way. From the bottom up it shows the archived agents (the newest 12, then `+N archived`), the active agents, the merge runner and main. Edges show where each level's work goes. The tab is built from the members, merge queue and tasks the app already follows live. In a terminal, SWARM lists the levels as text instead. Projects and a member's own chat don't show the tab.
