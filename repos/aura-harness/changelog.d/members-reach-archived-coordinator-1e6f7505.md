### Members can message a coordinator the Archive holds

##### Fixed

- A channel member can `send_to_agent` its coordinator, and see it with
  `list_agents` and `get_agent_state`, when the coordinator is in the
  Archive while its channel is still open. Before, every such message
  was refused as `unknown agent`, on this computer and from a cloud
  machine alike, though the coordinator went on running the channel and
  taking its members' reports. Archived members stay out of reach, and
  so does the coordinator of an archived channel.
- An agent can be addressed by its id cut short, to 8 hex characters or
  more, when only one agent it reaches starts so: logs and tool results
  print an id cut to 16 characters, and that form was refused. A cut id
  that several agents share is refused as ambiguous. Members on a cloud
  machine get this with the next node image.
