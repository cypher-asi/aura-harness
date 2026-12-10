### main builds again after the restart-pacing push

##### Fixed

- `aura-app` compiles again: the merge that brought in agents coming back
  one at a time after a restart kept two copies of the event loop's
  minute sweep. The one that also renews the agents' zID token stays.
  Two event-loop files that ended up one line over the 500-line limit
  are back under it.
