### A node's claim answer with extra output no longer turns its tools off

##### Fixed

- When a cloud node's claim answer came with other lines around it, the
  hub couldn't read it, took the node for one from before the protocol
  (no `git_ship`, no build), and turned its commit tools off. After an
  update it never tried again. The hub now reads the answer's JSON line,
  logs the answer when it can't, and tries an update again after an
  unreadable answer.
