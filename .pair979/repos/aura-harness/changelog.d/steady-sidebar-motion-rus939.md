### Sidebar spinners keep moving while you scroll

##### Fixed

- Desktop loading indicators now aim for one step per 60 Hz frame instead
  of 40 steps a second. Scrolling uses the time between frames even when
  the app cuts back on redraws under load. A pause no longer leaves a
  backlog of steps to rush through.
