### A cloud agent whose node couldn't be updated says so

##### Fixed

- When the hub can't bring a cloud agent's machine up to its own aura
  build (after a turn, or before one), the agent's cloud mark and a `!`
  after it turn red on its rows, a channel member's row says why, and
  its chat gets one note: "Couldn't update its cloud node: <why>.
  Tools stay off until it's updated." It used to be logged only. The
  next update that works clears it. A node left alone because a turn
  may be running there doesn't count as a failure.
