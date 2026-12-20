### Free a cloud slot held by a machine with no agent

##### Added

- `/cloud machines` lists the signed-in account's cloud machines, with
  each one's state, the agent recorded on it, and whether this app uses
  it. `/cloud destroy-machine <name>` destroys one of them by name,
  through the signed-in session, freeing its slot. Before, a sleeping
  machine with no agent on it kept its slot taken and nothing in the app
  could remove it. The destroy only acts on the machine named, and only
  when no agent is recorded on it, the app isn't using it and no agent
  is moving between machines; otherwise it says why and sends nothing.
  The cleanup at start still leaves such machines alone.
