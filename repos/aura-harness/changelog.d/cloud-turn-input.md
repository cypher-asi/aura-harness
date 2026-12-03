### Cloud agents read harness notices mid-turn

##### Added

- A harness notice for a cloud agent whose turn is running goes into
  that turn, as it does for a local agent, instead of waiting for a turn
  of its own: merge-queue failures, conflict warnings and replies reach a
  busy cloud member before its next model call. The hub sends it to the
  machine's chat run as `turn_input`, which the node gives to the turn's
  agent loop and records as a prompt before the reply. A notice the
  turn's conversation doesn't show when it ends runs next, at the front
  of the queue. Machines on an older `aura` get notices as before until
  they are updated: a node names what it takes in its claim
  (`NodeClaimed::features`). The user's own messages still wait in the
  queue.
