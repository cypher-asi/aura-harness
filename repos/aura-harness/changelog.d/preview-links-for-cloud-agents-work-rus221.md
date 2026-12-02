### Agents can hand you a link to what they are building

##### Added

- Agents have `publish_port`, `unpublish_port` and `published_ports`.
  An agent that starts a web app or service you could review publishes
  its port with a short label (`web`, `api`) and shares the link in its
  report or a message. Channel members are told to do so in their
  software-factory rules.
- The HOST tab lists the live links of the agent's host in a LINKS
  section under its title; a click opens one in your browser, and
  `/links` opens the tab. A link another agent published names it.
- On this computer a link is `http://localhost:<port>`, and the tool says
  public links are for agents on a cloud machine. Publishing a port
  nothing listens on is refused, a label is 1-20 of `a-z0-9-`, ports
  below 1024 are refused, and an agent holds at most five links.
- A link goes away when the agent unpublishes it or its port stops
  answering for about 15 seconds, so the list shows no dead links.
