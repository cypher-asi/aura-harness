### The loading animation while an agent works keeps a quicker pace

##### Fixed

- Spinners, the light across a working line, and the ring beside a running
  task or process were slow everywhere an agent was working. They stepped
  at most every 50 ms, and only every 150 ms when a spinner was all that
  moved. The light now crosses two characters a step, and the terminal
  steps the animation twice a tick. On the desktop, the steps between
  ticks retouch the quads already on screen instead of drawing the whole
  interface again.
