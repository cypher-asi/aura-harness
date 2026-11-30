### The loading animation while an agent works keeps a quicker pace

##### Fixed

- Spinners, the light across a working line, and the ring beside a running
  task or process were slow wherever an agent was working. A spinner
  turned every 50 ms, or every 150 ms when it was all that moved; the ring
  took 3 to 10 seconds a lap; the light crossed 20 characters a second.
  The terminal and the desktop now step them every 25 ms: a spinner turns
  and the ring moves each step, and the light crosses two characters. On
  the desktop, a step that moves nothing else retouches the quads already
  on screen instead of drawing the whole interface again. A terminal whose
  frames draw slowly still reads keys while something animates.
