### A turn right after a node update waits for the node, and errors show no HTML

##### Fixed

- A cloud turn started right after its node was updated failed with
  boxd's 502 page: the node was still restarting, so boxd's proxy
  answered for it. The turn now waits for the restarted node to answer
  before asking it anything. A call boxd's proxy can't deliver (a 502 or
  503, or a 504 for a read) waits for the node and is tried again up to
  four times, with a growing delay. A turn whose run still can't start
  waits for the node once more. It runs once either way, since its
  prompt goes out only after its run started.
- An error that came back as an HTML page reads as
  `boxd proxy returned 502 Bad Gateway (node not reachable)` instead of
  quoting the page. The page goes to the log, cut short.
- A node boxd's proxy still can't reach after that is checked on its own
  machine, through boxd's API rather than the proxy. When the node isn't
  running there (it died, or a new build won't serve), it is started
  again and claimed, and the turn runs on it. When it runs there and
  only the proxy is lost, the turn fails saying so, and that the agent
  needs moving to a new machine (`/local`, then `/cloud`).
