### Cloud agents' cost is priced, and the member card keeps up live

##### Fixed

- A cloud agent's member card no longer says "Not priced". Its machine
  now prices each turn at the model's list price and reports each model
  call as it ends, so tokens and cost rise while a cloud turn runs
  rather than only when it ends. Sessions copied from machines that
  priced nothing are priced when the app loads them.
- A cloud machine's cost is counted for as long as the machine lives,
  not only for the last hour of host samples, and is recorded on the
  machine's ledger (an `accrued` row every 5 minutes, when it sleeps and
  when the app closes), so it survives a restart. Stretches the machine
  was asleep or out of reach are not priced.

##### Changed

- The member card shows a `Machine` line for the agent placed on a cloud
  machine: what it cost so far and what it costs per hour, or `asleep`.
- The card of a member off screen redraws as soon as its usage, todos or
  queue change, in the terminal and the desktop app, and placement
  updates that change nothing no longer redraw the screen.
