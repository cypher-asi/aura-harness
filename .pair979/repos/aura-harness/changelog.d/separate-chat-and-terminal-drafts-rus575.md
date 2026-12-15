### The chat input and the terminal prompt keep separate drafts

##### Fixed

- Text typed in a chat's input no longer shows at the TERMINAL prompt
  after switching to it, in the desktop app and the terminal UI, and a
  command typed at the prompt no longer shows in the chat. Each agent
  keeps two drafts, its message and its command; switching between CHAT
  and TERMINAL, or between agents on either, brings back that view's own
  draft with its cursor and never loses the other. GRAPH, TIME, LOG and
  SWARM share the chat's draft. An unfinished edit of a queued message or
  a plan is given up when the tab switches to the other prompt, as an
  agent switch already did.
